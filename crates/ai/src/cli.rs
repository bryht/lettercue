//! 通过用户本机安装的命令行工具调用模型。
//!
//! 每次调用都遵守 LetterCue 的 CLI 安全限制：
//! - 用工具自身的参数关闭全部工具（命令执行、文件读写、联网等）；
//! - 在每次新建的空临时目录中运行，结束后删除；
//! - 不加载 MCP 服务器、插件和用户自己的配置；
//! - 只接受符合约定格式的 JSON 输出，其余丢弃。
//!
//! 做不到这些限制的工具标记为 [`Safety::Unverified`]，默认不允许使用。
//! 客户端只调用原样安装的官方 CLI，不读取、不保存任何登录凭据。

use crate::Backend;
use crate::error::AiError;
use crate::parse::extract_json;
use crate::prompt::Prompt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

/// 支持的命令行工具。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliKind {
    ClaudeCode,
    Codex,
    Ollama,
    /// Google Antigravity CLI（`agy`），使用 Gemini 模型。
    Antigravity,
}

impl CliKind {
    pub fn display_name(self) -> &'static str {
        match self {
            CliKind::ClaudeCode => "Claude Code",
            CliKind::Codex => "Codex",
            CliKind::Ollama => "Ollama",
            CliKind::Antigravity => "Antigravity",
        }
    }

    /// 默认的可执行文件名。
    pub fn default_program(self) -> &'static str {
        match self {
            CliKind::ClaudeCode => "claude",
            CliKind::Codex => "codex",
            CliKind::Ollama => "ollama",
            CliKind::Antigravity => "agy",
        }
    }

    /// 这个工具能否满足全部安全限制。
    pub fn safety(self) -> Safety {
        match self {
            CliKind::ClaudeCode | CliKind::Ollama | CliKind::Antigravity => Safety::Enforced,
            CliKind::Codex => Safety::Unverified(mail_core::i18n::tr(
                "尚未确认能完全关闭 Codex 的命令执行工具；只读沙箱仍可能读取临时目录之外的文件",
                "It isn't confirmed that Codex's command tools can be fully turned off; the read-only sandbox may still read files outside the temporary folder",
            )),
        }
    }
}

/// 安全限制的满足情况。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Safety {
    Enforced,
    Unverified(&'static str),
}

/// CLI 的登录方式，由用户在添加连接时标明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// 用 API 密钥登录，按量计费。
    ApiKey,
    /// 用 Pro、Max 等订阅套餐登录。使用受服务商条款约束。
    Subscription,
}

/// 思考强度：越低越快，越高越细致。为空时由工具自己决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    /// 不思考，只有部分 API 模型支持；命令行工具不提供这一项。
    Off,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl Effort {
    /// 命令行工具可用的强度，不含 [`Effort::Off`]。
    pub const ALL: [Effort; 5] = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::XHigh,
        Effort::Max,
    ];

    /// 命令行参数和设置文件中的写法。
    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Off => "off",
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::XHigh => "xhigh",
            Effort::Max => "max",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL
            .into_iter()
            .find(|e| e.as_str().eq_ignore_ascii_case(text))
    }
}

/// 一个 CLI 连接的配置。
#[derive(Debug, Clone)]
pub struct CliConfig {
    pub kind: CliKind,
    /// 可执行文件；为空时用默认名称在 PATH 中查找。
    pub program: Option<PathBuf>,
    pub model: Option<String>,
    /// 思考强度，只用于 Claude Code 和 Antigravity；其他工具忽略。
    pub effort: Option<Effort>,
    pub login: Login,
    pub timeout: Duration,
    /// 允许使用未能确认安全限制的工具（仅供开发验证）。
    pub allow_unverified: bool,
}

impl CliConfig {
    pub fn new(kind: CliKind) -> Self {
        Self {
            kind,
            program: None,
            model: None,
            effort: None,
            login: Login::Subscription,
            timeout: Duration::from_secs(180),
            allow_unverified: false,
        }
    }
}

/// 要执行的命令及其标准输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub stdin: String,
}

/// 通过 CLI 调用模型的后端。
#[derive(Debug, Clone)]
pub struct CliBackend {
    config: CliConfig,
    name: String,
}

impl CliBackend {
    pub fn new(config: CliConfig) -> Result<Self, AiError> {
        if let Safety::Unverified(reason) = config.kind.safety()
            && !config.allow_unverified
        {
            return Err(AiError::Unsafe {
                tool: config.kind.display_name().into(),
                reason: reason.into(),
            });
        }
        if config.kind == CliKind::Ollama && config.model.is_none() {
            return Err(AiError::Config(
                mail_core::i18n::tr(
                    "使用 Ollama 时需要指定模型，例如 --model qwen3",
                    "Ollama needs a model, for example --model qwen3",
                )
                .into(),
            ));
        }
        let name = match &config.model {
            Some(m) => format!("{} ({m})", config.kind.display_name()),
            None => config.kind.display_name().to_string(),
        };
        Ok(Self { config, name })
    }

    pub fn config(&self) -> &CliConfig {
        &self.config
    }

    /// 生成要执行的命令。单独拆出，便于检查安全参数。
    pub fn invocation(&self, prompt: &Prompt) -> Invocation {
        self.invocation_with(prompt, false)
    }

    /// 工具能否边生成边输出。
    pub fn supports_streaming(&self) -> bool {
        matches!(
            self.config.kind,
            CliKind::ClaudeCode | CliKind::Ollama | CliKind::Antigravity
        )
    }

    /// 生成要执行的命令；`stream` 为真时请求流式输出。
    pub fn invocation_with(&self, prompt: &Prompt, stream: bool) -> Invocation {
        let c = &self.config;
        let program: OsString = c
            .program
            .clone()
            .map(Into::into)
            .unwrap_or_else(|| c.kind.default_program().into());
        let mut args: Vec<OsString> = Vec::new();
        let mut push = |s: &str| args.push(s.into());
        let stdin = match c.kind {
            CliKind::ClaudeCode => {
                push("--print");
                push("--output-format");
                if stream {
                    // 逐段输出事件；结构化结果以 input_json_delta 片段到达。
                    push("stream-json");
                    push("--verbose");
                    push("--include-partial-messages");
                } else {
                    push("json");
                }
                // 关闭全部内置工具。
                push("--tools");
                push("");
                // 只用这里给出的（空的）MCP 配置，忽略用户和项目里的 MCP 服务器。
                push("--strict-mcp-config");
                push("--mcp-config");
                push(r#"{"mcpServers":{}}"#);
                // 只加载项目级设置；运行目录是空的临时目录，因此不会加载任何设置或钩子。
                push("--setting-sources");
                push("project");
                push("--disable-slash-commands");
                push("--no-session-persistence");
                if c.login == Login::ApiKey {
                    // 用 API 密钥登录时可用最小模式：跳过钩子、插件和 CLAUDE.md。
                    push("--bare");
                }
                push("--system-prompt");
                push(&prompt.system);
                push("--json-schema");
                push(&prompt.schema.to_string());
                if let Some(model) = &c.model {
                    push("--model");
                    push(model);
                }
                if let Some(effort) = c.effort {
                    push("--effort");
                    push(effort.as_str());
                }
                prompt.user.clone()
            }
            CliKind::Codex => {
                push("exec");
                push("--sandbox");
                push("read-only");
                push("--skip-git-repo-check");
                push("--color");
                push("never");
                if let Some(model) = &c.model {
                    push("--model");
                    push(model);
                }
                // 提示词从标准输入读取。
                push("-");
                prompt.combined()
            }
            CliKind::Ollama => {
                push("run");
                push(c.model.as_deref().unwrap_or_default());
                push("--format");
                push("json");
                prompt.combined()
            }
            CliKind::Antigravity => {
                // 不连接用户可能正在运行的共享 agy 服务，每次用独立的内嵌服务。
                push("--no-server");
                push("--disable-slash-commands");
                // agy 不能移除内置工具，改用本次会话的设置把它们全部拒绝，
                // 并覆盖用户 settings.json 里可能放宽的权限（显式拒绝规则优先于允许规则）。
                push("--settings");
                push(AGY_SETTINGS);
                // 不用 --json-schema：它让模型译完后再请求一次，把同样的结果重复输出一遍，
                // 每次多等 4 到 8 秒。格式要求已写在提示词里，结果由 run_agy 检查。
                // 提示词经标准输入以 NDJSON 传入，邮件内容不出现在命令行参数里；
                // 两种模式都用 stream-json，结果在最后的 result 事件中。
                push("--input-format");
                push("stream-json");
                push("--output-format");
                push("stream-json");
                // 模型名里可以已经带有思考强度（`gemini-4-carbon-low`），
                // 同时再给出不同的 --effort 会被 agy 拒绝，所以先拆开。
                let (model, effort) = match (&c.model, c.effort) {
                    (Some(model), Some(effort)) => (Some(split_agy_model(model).0), Some(effort)),
                    (model, effort) => (model.clone(), effort),
                };
                if let Some(model) = &model {
                    push("--model");
                    push(model);
                }
                if let Some(effort) = effort {
                    push("--effort");
                    push(effort.as_str());
                }
                let line = serde_json::json!({
                    "event": "user",
                    "message": { "content": prompt.combined() },
                });
                format!("{line}\n")
            }
        };
        Invocation {
            program,
            args,
            stdin,
        }
    }

    /// 调用 agy，直接采用模型第一遍的输出。
    /// 输出不是约定的格式时，再用 `--json-schema` 让 agy 强制格式重做一次。
    fn run_agy(&self, prompt: &Prompt, on_partial: &mut dyn FnMut(&str)) -> Result<Value, AiError> {
        let mut inv = self.invocation(prompt);
        let mut run = |inv: &Invocation| {
            let mut stream = AgyStream::default();
            let stdout = run_isolated(inv, self.config.timeout, &self.name, &mut |chunk| {
                if let Some(text) = stream.feed(chunk) {
                    on_partial(text);
                }
            })?;
            self.agy_result(&stdout)
        };
        match run(&inv) {
            Ok(value) if has_required_fields(&value, &prompt.schema) => Ok(value),
            Ok(_) | Err(AiError::InvalidOutput(_)) => {
                inv.args.push("--json-schema".into());
                inv.args.push(prompt.schema.to_string().into());
                run(&inv)
            }
            Err(e) => Err(e),
        }
    }

    fn parse_output(&self, stdout: &str) -> Result<Value, AiError> {
        match self.config.kind {
            CliKind::ClaudeCode => self.claude_envelope(extract_json(stdout)?),
            CliKind::Antigravity => self.agy_result(stdout),
            CliKind::Codex | CliKind::Ollama => extract_json(stdout),
        }
    }

    /// 解析 `stream-json` 输出：取最后一个 `result` 事件。
    fn parse_stream_output(&self, stdout: &str) -> Result<Value, AiError> {
        match self.config.kind {
            CliKind::ClaudeCode => {
                let result = stdout
                    .lines()
                    .rev()
                    .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
                    .find(|v| v.get("type").and_then(Value::as_str) == Some("result"))
                    .ok_or_else(|| {
                        AiError::InvalidOutput(
                            mail_core::i18n::tr(
                                "Claude Code 输出缺少结果",
                                "The Claude Code output has no result",
                            )
                            .into(),
                        )
                    })?;
                self.claude_envelope(result)
            }
            CliKind::Antigravity => self.agy_result(stdout),
            CliKind::Codex | CliKind::Ollama => extract_json(stdout),
        }
    }

    /// 解析 agy 的 `stream-json` 输出：取最后一个 `result` 事件。
    fn agy_result(&self, stdout: &str) -> Result<Value, AiError> {
        let missing = || {
            AiError::InvalidOutput(
                mail_core::i18n::tr(
                    "Antigravity 输出缺少结果",
                    "The Antigravity output has no result",
                )
                .into(),
            )
        };
        let result = stdout
            .lines()
            .rev()
            .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
            .find(|v| v.get("event").and_then(Value::as_str) == Some("result"))
            .and_then(|v| v.get("result").cloned())
            .ok_or_else(missing)?;
        if result.get("status").and_then(Value::as_str) != Some("SUCCESS") {
            let detail = result
                .get("error")
                .and_then(Value::as_str)
                .filter(|e| !e.trim().is_empty())
                .unwrap_or(mail_core::i18n::tr("未知错误", "unknown error"))
                .to_string();
            return Err(AiError::Failed {
                tool: self.name.clone(),
                code: None,
                detail,
            });
        }
        if let Some(v @ Value::Object(_)) = result.get("structured_output") {
            return Ok(v.clone());
        }
        match result.get("response").and_then(Value::as_str) {
            Some(text) => extract_json(text),
            None => Err(missing()),
        }
    }

    fn claude_envelope(&self, envelope: Value) -> Result<Value, AiError> {
        if envelope.get("is_error").and_then(Value::as_bool) == Some(true) {
            let detail = envelope
                .get("result")
                .and_then(Value::as_str)
                .unwrap_or(mail_core::i18n::tr("未知错误", "unknown error"))
                .to_string();
            return Err(AiError::Failed {
                tool: self.name.clone(),
                code: None,
                detail,
            });
        }
        if let Some(v @ Value::Object(_)) = envelope.get("structured_output") {
            return Ok(v.clone());
        }
        match envelope.get("result").and_then(Value::as_str) {
            Some(text) => extract_json(text),
            None => Err(AiError::InvalidOutput(
                mail_core::i18n::tr(
                    "Claude Code 输出缺少结果",
                    "The Claude Code output has no result",
                )
                .into(),
            )),
        }
    }
}

/// 对象是否包含 JSON Schema 顶层要求的全部字段。
fn has_required_fields(value: &Value, schema: &Value) -> bool {
    schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .all(|field| value.get(field).is_some())
}

/// 把 Claude Code `stream-json` 输出的事件拼成已生成的 JSON 文本。
#[derive(Default)]
struct ClaudeStream {
    line: String,
    generated: String,
}

impl ClaudeStream {
    /// 输入一段标准输出；有新内容时返回目前为止生成的文本。
    fn feed(&mut self, chunk: &str) -> Option<&str> {
        self.line.push_str(chunk);
        let mut changed = false;
        while let Some(pos) = self.line.find('\n') {
            let line: String = self.line.drain(..=pos).collect();
            let Ok(event) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if event.get("type").and_then(Value::as_str) != Some("stream_event") {
                continue;
            }
            let delta = &event["event"]["delta"];
            let piece = match delta.get("type").and_then(Value::as_str) {
                Some("input_json_delta") => delta.get("partial_json"),
                Some("text_delta") => delta.get("text"),
                _ => None,
            };
            if let Some(piece) = piece.and_then(Value::as_str) {
                self.generated.push_str(piece);
                changed = true;
            }
        }
        changed.then_some(self.generated.as_str())
    }
}

/// 本次 agy 会话的设置（`--settings`，不写入用户的设置文件）：
/// - 关闭 Auto 模式，工具权限设为 strict：无界面运行时需要确认的操作一律被拒绝；
/// - 不允许访问工作区（空的临时目录）之外的文件；
/// - 显式拒绝执行命令、读写文件（含 edit_file）、打开网址和调用 MCP 工具，
///   即使用户自己的 settings.json 放行了这些操作。
///
/// agy 仍会把内置的 search_web 交给 Gemini 的联网搜索，这和处理邮件的是同一服务商。
const AGY_SETTINGS: &str = r#"{"agentMode":"","toolPermission":"strict","allowNonWorkspaceAccess":false,"enableTerminalSandbox":true,"permissions":{"allow":[],"ask":[],"deny":["command(*)","read_file(*)","write_file(*)","execute_url(*)","mcp(*)"]}}"#;

/// 把 agy `stream-json` 输出中模型回复的文本片段拼起来。
#[derive(Default)]
struct AgyStream {
    line: String,
    generated: String,
}

impl AgyStream {
    /// 输入一段标准输出；有新内容时返回目前为止生成的文本。
    fn feed(&mut self, chunk: &str) -> Option<&str> {
        self.line.push_str(chunk);
        let mut changed = false;
        while let Some(pos) = self.line.find('\n') {
            let line: String = self.line.drain(..=pos).collect();
            let Ok(event) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            let step = &event["step_update"];
            if event.get("event").and_then(Value::as_str) != Some("step_update")
                || step.get("step_type").and_then(Value::as_str) != Some("agent_response")
            {
                continue;
            }
            if let Some(piece) = step.get("text_delta").and_then(Value::as_str) {
                self.generated.push_str(piece);
                changed = true;
            }
        }
        changed.then_some(self.generated.as_str())
    }
}

impl Backend for CliBackend {
    fn name(&self) -> &str {
        &self.name
    }

    fn complete(&self, prompt: &Prompt) -> Result<Value, AiError> {
        if self.config.kind == CliKind::Antigravity {
            return self.run_agy(prompt, &mut |_| {});
        }
        let inv = self.invocation(prompt);
        let stdout = run_isolated(&inv, self.config.timeout, &self.name, &mut |_| {})?;
        self.parse_output(&stdout)
    }

    fn complete_streaming(
        &self,
        prompt: &Prompt,
        on_partial: &mut dyn FnMut(&str),
    ) -> Result<Value, AiError> {
        if !self.supports_streaming() {
            return self.complete(prompt);
        }
        if self.config.kind == CliKind::Antigravity {
            return self.run_agy(prompt, on_partial);
        }
        let inv = self.invocation_with(prompt, true);
        let stdout = match self.config.kind {
            CliKind::ClaudeCode => {
                let mut stream = ClaudeStream::default();
                run_isolated(&inv, self.config.timeout, &self.name, &mut |chunk| {
                    if let Some(text) = stream.feed(chunk) {
                        on_partial(text);
                    }
                })?
            }
            _ => {
                let mut generated = String::new();
                run_isolated(&inv, self.config.timeout, &self.name, &mut |chunk| {
                    generated.push_str(chunk);
                    on_partial(&generated);
                })?
            }
        };
        self.parse_stream_output(&stdout)
    }
}

/// 在新建的空临时目录中运行命令，结束后删除目录。
/// 标准输出每到达一段就交给 `on_chunk`（按完整的 UTF-8 字符切分），最后返回全部输出。
fn run_isolated(
    inv: &Invocation,
    timeout: Duration,
    tool: &str,
    on_chunk: &mut dyn FnMut(&str),
) -> Result<String, AiError> {
    let workdir = tempfile::Builder::new().prefix("lettercue-ai-").tempdir()?;
    let program = resolve_program(&inv.program);
    let args = batch_safe_args(&program, &inv.args);

    let mut command = Command::new(&program);
    #[cfg(windows)]
    {
        // 不为 CLI（以及 npm 的 .cmd 外壳）新开控制台窗口；输入输出都经管道传递。
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .args(&args)
        .current_dir(workdir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                AiError::NotInstalled(inv.program.to_string_lossy().into_owned())
            }
            _ => AiError::Io(e),
        })?;

    let mut stdin = child.stdin.take().expect("stdin is piped");
    let input = inv.stdin.clone();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let mut out = child.stdout.take().expect("stdout is piped");
    let (tx, rx) = mpsc::channel::<String>();
    let reader = thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match out.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    let valid = match std::str::from_utf8(&pending) {
                        Ok(s) => s.len(),
                        Err(e) => e.valid_up_to(),
                    };
                    if valid > 0 {
                        let text = String::from_utf8_lossy(&pending[..valid]).into_owned();
                        pending.drain(..valid);
                        if tx.send(text).is_err() {
                            break;
                        }
                    }
                }
            }
        }
        if !pending.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&pending).into_owned());
        }
    });
    let mut err = child.stderr.take().expect("stderr is piped");
    let err_reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });

    let deadline = Instant::now() + timeout;
    let mut stdout = String::new();
    let kill = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
        AiError::Timeout {
            tool: tool.into(),
            timeout,
        }
    };
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(chunk) => {
                on_chunk(&chunk);
                stdout.push_str(&chunk);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => return Err(kill(&mut child)),
        }
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    let status = match child.wait_timeout(remaining)? {
        Some(status) => status,
        None => return Err(kill(&mut child)),
    };
    let _ = writer.join();
    let _ = reader.join();
    let stderr = err_reader.join().unwrap_or_default();
    drop(workdir);

    if !status.success() {
        let detail = tail(if stderr.trim().is_empty() {
            &stdout
        } else {
            &stderr
        });
        return Err(AiError::Failed {
            tool: tool.into(),
            code: status.code(),
            detail,
        });
    }
    Ok(stdout)
}

/// 列出 Ollama 已下载（或已登录可用）的模型，供界面选择。
///
/// 只运行 `ollama list`，不传入任何邮件内容。
pub fn ollama_models(program: Option<&std::path::Path>) -> Result<Vec<String>, AiError> {
    let inv = Invocation {
        program: program
            .map(|p| p.as_os_str().to_owned())
            .unwrap_or_else(|| CliKind::Ollama.default_program().into()),
        args: vec!["list".into()],
        stdin: String::new(),
    };
    let stdout = run_isolated(&inv, Duration::from_secs(20), "Ollama", &mut |_| {})?;
    Ok(parse_ollama_list(&stdout))
}

/// 解析 `ollama list` 的输出：跳过表头，取每行第一列。
fn parse_ollama_list(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .skip_while(|l| !l.trim_start().starts_with("NAME"))
        .skip(1)
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

/// Antigravity 提供的一个模型，以及它支持的思考强度（从低到高）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgyModel {
    /// 交给 `--model` 的名称，不含思考强度，例如 `gemini-4-carbon`。
    pub id: String,
    /// 显示名称，例如 `Gemini 4 Carbon`。
    pub name: String,
    pub efforts: Vec<Effort>,
}

/// 列出当前登录的账号在 Antigravity 中可用的模型，供界面选择。
///
/// 只运行 `agy models`，不传入任何邮件内容。
pub fn agy_models(program: Option<&std::path::Path>) -> Result<Vec<AgyModel>, AiError> {
    let inv = Invocation {
        program: program
            .map(|p| p.as_os_str().to_owned())
            .unwrap_or_else(|| CliKind::Antigravity.default_program().into()),
        args: vec!["models".into()],
        stdin: String::new(),
    };
    let stdout = run_isolated(&inv, Duration::from_secs(30), "Antigravity", &mut |_| {})?;
    Ok(parse_agy_models(&stdout))
}

/// 解析 `agy models` 的输出：每行是 `gemini-4-carbon-low<TAB>Gemini 4 Carbon (Low)`，
/// 同一模型的各个思考强度合并成一项。
fn parse_agy_models(stdout: &str) -> Vec<AgyModel> {
    let mut models: Vec<AgyModel> = Vec::new();
    for line in stdout.lines() {
        let Some((slug, name)) = line.split_once('\t') else {
            continue;
        };
        let (id, effort) = split_agy_model(slug);
        let name = name.trim();
        let name = match (effort, name.rsplit_once(" (")) {
            (Some(_), Some((base, _))) => base,
            _ => name,
        };
        if id.is_empty() {
            continue;
        }
        let index = models.iter().position(|m| m.id == id).unwrap_or_else(|| {
            models.push(AgyModel {
                id,
                name: name.to_string(),
                efforts: Vec::new(),
            });
            models.len() - 1
        });
        if let Some(effort) = effort {
            models[index].efforts.push(effort);
        }
    }
    for m in &mut models {
        m.efforts.sort_by_key(|e| *e as u8);
        m.efforts.dedup();
    }
    models
}

/// 把 agy 的模型名拆成模型和思考强度：
/// `gemini-4-carbon-low` 和 `Gemini 4 Carbon (Low)` 都得到 `gemini-4-carbon` 和 `low`。
/// 不带思考强度的名称原样返回。
pub fn split_agy_model(model: &str) -> (String, Option<Effort>) {
    let model = model.trim();
    if let Some((base, rest)) = model.rsplit_once(" (")
        && let Some(effort) = rest.strip_suffix(')').and_then(Effort::parse)
    {
        let id = base.trim().to_ascii_lowercase().replace(' ', "-");
        return (id, Some(effort));
    }
    if let Some((base, rest)) = model.rsplit_once('-')
        && let Some(effort) = Effort::parse(rest)
    {
        return (base.to_string(), Some(effort));
    }
    (model.to_string(), None)
}

/// Ollama Cloud 公开的模型目录。
pub const OLLAMA_CLOUD_CATALOG: &str = "https://ollama.com/api/tags";

/// 从 ollama.com 实时读取 Ollama Cloud 目前提供的云端模型，
/// 返回可交给本机 `ollama` 命令使用的名称（例如 `gpt-oss:120b-cloud`）。
///
/// 只发出一次不带任何凭据的 GET 请求，不传入邮件内容。
/// 云端模型要在终端运行过 `ollama signin` 才能使用。
pub fn ollama_cloud_models() -> Result<Vec<String>, AiError> {
    let tool = "Ollama Cloud";
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let mut resp = agent
        .get(OLLAMA_CLOUD_CATALOG)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| AiError::Network {
            tool: tool.into(),
            detail: e.to_string(),
        })?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| AiError::Network {
            tool: tool.into(),
            detail: e.to_string(),
        })?;
    if !(200..300).contains(&status) {
        return Err(AiError::Http {
            tool: tool.into(),
            status,
            detail: text.trim().chars().take(300).collect(),
        });
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| AiError::Network {
        tool: tool.into(),
        detail: mail_core::t!(
            "模型目录格式不对：{e}",
            "The model list has an unexpected format: {e}"
        ),
    })?;
    Ok(parse_cloud_catalog(&value))
}

/// 解析 `https://ollama.com/api/tags`：`{"models":[{"name":"gpt-oss:120b"}, …]}`。
fn parse_cloud_catalog(value: &Value) -> Vec<String> {
    let mut names: Vec<String> = value
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("name").or_else(|| m.get("model"))?.as_str())
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(cloud_model_name)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// 云端目录里的名称在本机 `ollama` 命令中要带上 `cloud` 标记：
/// `gpt-oss:120b` → `gpt-oss:120b-cloud`，`glm-4.6` → `glm-4.6:cloud`。
pub fn cloud_model_name(name: &str) -> String {
    let name = name.trim();
    if name.ends_with("-cloud") || name.ends_with(":cloud") {
        name.to_string()
    } else if let Some(base) = name.strip_suffix(":latest") {
        format!("{base}:cloud")
    } else if name.contains(':') {
        format!("{name}-cloud")
    } else {
        format!("{name}:cloud")
    }
}

fn tail(s: &str) -> String {
    let lines: Vec<&str> = s.trim().lines().collect();
    let start = lines.len().saturating_sub(5);
    lines[start..].join("\n")
}

/// 在 Windows 上，npm 安装的命令是 `.cmd` 文件，需要显式查找。
/// npm 在 Windows 上安装的命令是 `.cmd` 批处理文件（内容类似 `node cli.js %*`）。
/// cmd.exe 无法可靠传递含换行的参数，Rust 也会拒绝执行，
/// 因此目标是批处理文件时把参数里的换行换成空格。只有系统提示含换行，压平后含义不变。
fn batch_safe_args(program: &std::path::Path, args: &[OsString]) -> Vec<OsString> {
    let is_batch = program
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if !is_batch {
        return args.to_vec();
    }
    args.iter()
        .map(|a| match a.to_str() {
            Some(s) if s.contains(['\n', '\r']) => s
                .split(['\n', '\r'])
                .filter(|l| !l.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" ")
                .into(),
            _ => a.clone(),
        })
        .collect()
}

#[cfg(windows)]
fn resolve_program(program: &std::ffi::OsStr) -> PathBuf {
    let p = PathBuf::from(program);
    if p.extension().is_some() || p.components().count() > 1 {
        return p;
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for ext in ["exe", "cmd", "bat"] {
                let candidate = dir.join(&p).with_extension(ext);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    p
}

#[cfg(not(windows))]
fn resolve_program(program: &std::ffi::OsStr) -> PathBuf {
    PathBuf::from(program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prompt() -> Prompt {
        Prompt {
            system: "SYSTEM".into(),
            user: "USER".into(),
            schema: json!({"type": "object"}),
        }
    }

    fn args(inv: &Invocation) -> Vec<String> {
        inv.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|w| w[0] == flag && w[1] == value)
    }

    #[test]
    fn claude_invocation_disables_tools_and_external_config() {
        let backend = CliBackend::new(CliConfig::new(CliKind::ClaudeCode)).unwrap();
        let inv = backend.invocation(&prompt());
        let a = args(&inv);
        assert_eq!(inv.program, "claude");
        assert!(a.contains(&"--print".to_string()));
        assert!(has_pair(&a, "--tools", ""));
        assert!(a.contains(&"--strict-mcp-config".to_string()));
        assert!(has_pair(&a, "--mcp-config", r#"{"mcpServers":{}}"#));
        assert!(has_pair(&a, "--setting-sources", "project"));
        assert!(a.contains(&"--disable-slash-commands".to_string()));
        assert!(a.contains(&"--no-session-persistence".to_string()));
        assert!(has_pair(&a, "--system-prompt", "SYSTEM"));
        assert!(!a.contains(&"--bare".to_string()));
        // 邮件内容只经标准输入传入，不出现在命令行参数里。
        assert_eq!(inv.stdin, "USER");
        assert!(!a.iter().any(|x| x.contains("USER")));
    }

    #[test]
    fn claude_api_key_login_uses_bare_mode() {
        let mut config = CliConfig::new(CliKind::ClaudeCode);
        config.login = Login::ApiKey;
        let inv = CliBackend::new(config).unwrap().invocation(&prompt());
        assert!(args(&inv).contains(&"--bare".to_string()));
    }

    #[test]
    fn codex_is_refused_unless_explicitly_allowed() {
        let err = CliBackend::new(CliConfig::new(CliKind::Codex)).unwrap_err();
        assert!(matches!(err, AiError::Unsafe { .. }));
        let mut config = CliConfig::new(CliKind::Codex);
        config.allow_unverified = true;
        let inv = CliBackend::new(config).unwrap().invocation(&prompt());
        assert!(has_pair(&args(&inv), "--sandbox", "read-only"));
        assert_eq!(inv.stdin, "SYSTEM\n\nUSER");
    }

    #[test]
    fn ollama_requires_model_and_requests_json() {
        assert!(CliBackend::new(CliConfig::new(CliKind::Ollama)).is_err());
        let mut config = CliConfig::new(CliKind::Ollama);
        config.model = Some("qwen3".into());
        let inv = CliBackend::new(config).unwrap().invocation(&prompt());
        assert_eq!(args(&inv), vec!["run", "qwen3", "--format", "json"]);
    }

    #[test]
    fn parses_claude_structured_output_and_errors() {
        let backend = CliBackend::new(CliConfig::new(CliKind::ClaudeCode)).unwrap();
        let ok = r#"{"type":"result","is_error":false,"result":"","structured_output":{"x":1}}"#;
        assert_eq!(backend.parse_output(ok).unwrap(), json!({"x": 1}));
        let text = r#"{"type":"result","is_error":false,"result":"```json\n{\"x\":2}\n```"}"#;
        assert_eq!(backend.parse_output(text).unwrap(), json!({"x": 2}));
        let err = r#"{"type":"result","is_error":true,"result":"Not logged in"}"#;
        assert!(matches!(
            backend.parse_output(err),
            Err(AiError::Failed { .. })
        ));
    }

    #[test]
    fn claude_streaming_invocation_requests_partial_events() {
        let backend = CliBackend::new(CliConfig::new(CliKind::ClaudeCode)).unwrap();
        let a = args(&backend.invocation_with(&prompt(), true));
        assert!(has_pair(&a, "--output-format", "stream-json"));
        assert!(a.contains(&"--verbose".to_string()));
        assert!(a.contains(&"--include-partial-messages".to_string()));
        assert!(has_pair(&a, "--tools", ""));
    }

    #[test]
    fn claude_stream_events_are_assembled() {
        let events = [
            r#"{"type":"system","subtype":"init"}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"StructuredOutput"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"{\"body\": \"Hi Ma"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"ya\"}"}}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"","structured_output":{"body":"Hi Maya"}}"#,
        ];
        let all = events.join("\n") + "\n";
        let mut stream = ClaudeStream::default();
        let mut seen = Vec::new();
        // 故意按不对齐的位置切分，模拟管道里的任意分段。
        for chunk in all.as_bytes().chunks(37) {
            if let Some(text) = stream.feed(std::str::from_utf8(chunk).unwrap()) {
                seen.push(text.to_string());
            }
        }
        assert_eq!(seen.last().unwrap(), r#"{"body": "Hi Maya"}"#);
        assert_eq!(
            crate::partial_string_field(&seen[0], "body").as_deref(),
            Some("Hi Ma")
        );
        let backend = CliBackend::new(CliConfig::new(CliKind::ClaudeCode)).unwrap();
        assert_eq!(
            backend.parse_stream_output(&all).unwrap(),
            json!({"body": "Hi Maya"})
        );
    }

    #[test]
    fn agy_invocation_denies_tools_and_reads_prompt_from_stdin() {
        let mut config = CliConfig::new(CliKind::Antigravity);
        config.model = Some("gemini-3-flash".into());
        let inv = CliBackend::new(config).unwrap().invocation(&prompt());
        let a = args(&inv);
        assert_eq!(inv.program, "agy");
        assert!(a.contains(&"--no-server".to_string()));
        assert!(a.contains(&"--disable-slash-commands".to_string()));
        assert!(has_pair(&a, "--input-format", "stream-json"));
        assert!(has_pair(&a, "--output-format", "stream-json"));
        assert!(!a.contains(&"--json-schema".to_string()));
        assert!(has_pair(&a, "--model", "gemini-3-flash"));
        assert!(!a.iter().any(|x| x.contains("dangerously")));
        let settings: Value = serde_json::from_str(AGY_SETTINGS).unwrap();
        assert!(has_pair(&a, "--settings", AGY_SETTINGS));
        assert_eq!(settings["toolPermission"], "strict");
        assert_eq!(settings["agentMode"], "");
        assert_eq!(settings["allowNonWorkspaceAccess"], false);
        let deny: Vec<&str> = settings["permissions"]["deny"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for rule in ["command(*)", "read_file(*)", "write_file(*)", "mcp(*)"] {
            assert!(deny.contains(&rule), "{rule}");
        }
        // 邮件内容只经标准输入传入，不出现在命令行参数里。
        assert!(!a.iter().any(|x| x.contains("USER")));
        let line: Value = serde_json::from_str(inv.stdin.trim_end()).unwrap();
        assert_eq!(line["event"], "user");
        assert_eq!(line["message"]["content"], "SYSTEM\n\nUSER");
        assert!(inv.stdin.ends_with('\n'));
    }

    /// 假的 agy：记下每次的参数；不带 --json-schema 时回复 `first`，带时回复 {"body":"retry"}。
    #[cfg(unix)]
    fn fake_agy(dir: &std::path::Path, first: &str) -> CliBackend {
        let event = |response: &str| {
            json!({"event": "result", "result": {"status": "SUCCESS", "response": response}})
                .to_string()
        };
        std::fs::write(dir.join("first"), event(first)).unwrap();
        std::fs::write(dir.join("retry"), event(r#"{"body":"retry"}"#)).unwrap();
        let program = dir.join("agy");
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-agy.sh");
        std::os::unix::fs::symlink(script, &program).unwrap();
        let mut config = CliConfig::new(CliKind::Antigravity);
        config.program = Some(program);
        CliBackend::new(config).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn agy_uses_the_first_output_and_retries_only_bad_ones() {
        let mut prompt = prompt();
        prompt.schema = json!({"type": "object", "required": ["body"]});
        for (first, body, calls) in [
            (r#"{"body":"first"}"#, "first", 1),
            ("```json\n{\"body\":\"first\"}\n```", "first", 1),
            ("Sorry, no JSON", "retry", 2),
            (r#"{"text":"wrong field"}"#, "retry", 2),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let backend = fake_agy(dir.path(), first);
            assert_eq!(
                backend.complete(&prompt).unwrap(),
                json!({"body": body}),
                "{first}"
            );
            let log = std::fs::read_to_string(dir.path().join("calls")).unwrap();
            assert_eq!(log.lines().count(), calls, "{first}");
        }
    }

    #[test]
    fn effort_is_passed_to_tools_that_support_it() {
        let with = |kind, model: Option<&str>, effort| {
            let mut config = CliConfig::new(kind);
            config.model = model.map(str::to_string);
            config.effort = effort;
            args(&CliBackend::new(config).unwrap().invocation(&prompt()))
        };
        let low = Some(Effort::Low);
        let a = with(CliKind::ClaudeCode, Some("sonnet"), low);
        assert!(has_pair(&a, "--model", "sonnet") && has_pair(&a, "--effort", "low"));
        let a = with(CliKind::Antigravity, Some("gemini-4-carbon"), low);
        assert!(has_pair(&a, "--model", "gemini-4-carbon") && has_pair(&a, "--effort", "low"));
        let a = with(CliKind::Antigravity, None, low);
        assert!(has_pair(&a, "--effort", "low") && !a.contains(&"--model".to_string()));
        // 名称已带思考强度时不能再给出冲突的 --effort。
        let a = with(CliKind::Antigravity, Some("gemini-4-carbon-high"), low);
        assert!(has_pair(&a, "--model", "gemini-4-carbon") && has_pair(&a, "--effort", "low"));
        let a = with(CliKind::Antigravity, Some("gemini-4-carbon-high"), None);
        assert!(has_pair(&a, "--model", "gemini-4-carbon-high"));
        assert!(!a.contains(&"--effort".to_string()));
        let a = with(CliKind::Ollama, Some("qwen3"), low);
        assert!(!a.contains(&"--effort".to_string()));
    }

    #[test]
    fn parses_agy_models() {
        let out = "gemini-4-neon-high\tGemini 4 Neon (High)\n\
                   gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)\n\
                   gemini-4-neon-low\tGemini 4 Neon (Low)\r\n\
                   gemini-next\tGemini Next\n\
                   Fetching available models...\n";
        assert_eq!(
            parse_agy_models(out),
            vec![
                AgyModel {
                    id: "gemini-4-neon".into(),
                    name: "Gemini 4 Neon".into(),
                    efforts: vec![Effort::Low, Effort::High, Effort::XHigh],
                },
                AgyModel {
                    id: "gemini-next".into(),
                    name: "Gemini Next".into(),
                    efforts: vec![],
                },
            ]
        );
        assert_eq!(
            split_agy_model("Gemini 4 Carbon (Low)"),
            ("gemini-4-carbon".into(), Some(Effort::Low))
        );
        assert_eq!(split_agy_model("my-model"), ("my-model".into(), None));
    }

    #[test]
    fn parses_agy_stream_output() {
        let backend = CliBackend::new(CliConfig::new(CliKind::Antigravity)).unwrap();
        let events = [
            r#"{"event":"init","conversation_id":"c1","init":{"cwd":"/tmp/x"}}"#,
            r#"{"event":"step_update","step_update":{"step_index":0,"state":"DONE","step_type":"user_input"}}"#,
            r#"{"event":"step_update","step_update":{"step_index":1,"state":"RUNNING","step_type":"agent_response","text_delta":"{\"body\": \"Hi Ma"}}"#,
            r#"{"event":"step_update","step_update":{"step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"ya\"}"}}"#,
            r#"{"event":"step_update","step_update":{"step_index":2,"state":"DONE","step_type":"finish"}}"#,
            r#"{"event":"result","result":{"status":"SUCCESS","response":"{\"body\":\"Hi Maya\"}\n","structured_output":{"body":"Hi Maya"}}}"#,
        ];
        let all = events.join("\n") + "\n";
        let mut stream = AgyStream::default();
        let mut seen = Vec::new();
        for chunk in all.as_bytes().chunks(29) {
            if let Some(text) = stream.feed(std::str::from_utf8(chunk).unwrap()) {
                seen.push(text.to_string());
            }
        }
        assert_eq!(seen.last().unwrap(), r#"{"body": "Hi Maya"}"#);
        assert_eq!(
            backend.parse_stream_output(&all).unwrap(),
            json!({"body": "Hi Maya"})
        );
        // 没有结构化结果时从回复文本中取 JSON。
        let text = r#"{"event":"result","result":{"status":"SUCCESS","response":"```json\n{\"x\":2}\n```"}}"#;
        assert_eq!(backend.parse_output(text).unwrap(), json!({"x": 2}));
        let err = r#"{"event":"result","result":{"status":"ERROR","response":"","error":"authentication failed or timed out"}}"#;
        match backend.parse_output(err) {
            Err(AiError::Failed { detail, .. }) => assert!(detail.contains("authentication")),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            backend.parse_output("not json"),
            Err(AiError::InvalidOutput(_))
        ));
    }

    #[test]
    fn batch_files_get_single_line_args() {
        let args: Vec<OsString> = vec![
            "--system-prompt".into(),
            "line one\nline two\r\n- three".into(),
        ];
        let flat = batch_safe_args(std::path::Path::new("C:/npm/claude.CMD"), &args);
        assert_eq!(flat[1], OsString::from("line one line two - three"));
        let same = batch_safe_args(std::path::Path::new("/usr/bin/claude"), &args);
        assert_eq!(same, args);
    }

    #[test]
    fn parses_ollama_list() {
        let out = "NAME                ID              SIZE      MODIFIED\n\
                   qwen3:latest        500a1f067a9f    5.2 GB    2 days ago\n\
                   gpt-oss:120b-cloud  569662207105    -         3 weeks ago\n";
        assert_eq!(
            parse_ollama_list(out),
            vec!["qwen3:latest", "gpt-oss:120b-cloud"]
        );
        assert!(parse_ollama_list("NAME ID SIZE MODIFIED\n").is_empty());
    }

    #[test]
    fn parses_cloud_catalog() {
        let v = serde_json::json!({ "models": [
            { "name": "gpt-oss:120b", "model": "gpt-oss:120b", "size": 65369818941u64 },
            { "name": "glm-4.6", "model": "glm-4.6" },
            { "model": "kimi-k2:1t" },
            { "name": "minimax-m2:latest" },
            { "name": "deepseek-v3.1:671b-cloud" },
            { "name": "gpt-oss:120b" },
            { "size": 1 }
        ]});
        assert_eq!(
            parse_cloud_catalog(&v),
            vec![
                "deepseek-v3.1:671b-cloud",
                "glm-4.6:cloud",
                "gpt-oss:120b-cloud",
                "kimi-k2:1t-cloud",
                "minimax-m2:cloud",
            ]
        );
        assert!(parse_cloud_catalog(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn missing_program_is_reported() {
        let mut config = CliConfig::new(CliKind::ClaudeCode);
        config.program = Some("lettercue-no-such-cli".into());
        let backend = CliBackend::new(config).unwrap();
        assert!(matches!(
            backend.complete(&prompt()),
            Err(AiError::NotInstalled(_))
        ));
    }
}
