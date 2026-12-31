//! AI 连接：保存多个连接（API 密钥直连、Claude Code、Ollama、Antigravity），选择当前使用的一个。
//!
//! 连接本身记在设置文件里；API 密钥只存入系统凭据管理器，不写入任何文件。
//! 命令行参数 `--backend` 等指定的连接只用于本次运行，不会改写保存的选择。

use crate::icons::{Glyph, Icon};
use crate::lang::tr;
use crate::settings::Settings;
use ai::api::{ApiBackend, ApiConfig, ApiModel, is_loopback, suggested_effort, url_host};
use ai::cli::{CliBackend, CliConfig, CliKind, Effort, Login};
use ai::{AiError, Backend};
use dioxus::prelude::*;
use futures_channel::oneshot;
use mail_core::APP_NAME;
use mail_sync::credentials::{KeyringStore, SecretStore};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 当前使用的连接。启动时取命令行参数或保存的选择，在“设置 › AI 设置”中切换。
pub static CURRENT: GlobalSignal<AiConnection> = Signal::global(|| {
    crate::ARGS
        .get()
        .map(|a| a.ai.conn.clone())
        .unwrap_or_default()
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnKind {
    Claude,
    Ollama,
    /// 用 API 密钥直连服务商（Claude 或 OpenAI 兼容接口）。
    Api,
    /// 未能确认安全限制，只能用命令行参数临时启用。
    Codex,
    /// Google Antigravity CLI（`agy`），使用 Gemini 模型。
    Antigravity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiConnection {
    pub id: String,
    pub kind: ConnKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 思考强度；为空时由工具或服务自己决定。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    /// CLI 用 API 密钥登录（按量计费）；否则按订阅套餐处理。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub api_key_login: bool,
    /// 可执行文件；为空时在 PATH 中查找。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    /// API 接口的地址。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// 服务商名称，例如 DeepSeek。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// 系统凭据管理器中存有这个连接的 API 密钥（本机服务通常不需要密钥）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_api_key: bool,
}

impl Default for AiConnection {
    /// 没有任何设置时使用 Claude Code。
    fn default() -> Self {
        Self::cli(ConnKind::Claude)
    }
}

impl AiConnection {
    pub fn cli(kind: ConnKind) -> Self {
        Self {
            id: match kind {
                ConnKind::Claude => "claude",
                ConnKind::Ollama => "ollama",
                ConnKind::Codex => "codex",
                ConnKind::Antigravity => "antigravity",
                ConnKind::Api => "api",
            }
            .into(),
            kind,
            model: None,
            effort: None,
            api_key_login: false,
            program: None,
            base_url: None,
            provider: None,
            has_api_key: false,
        }
    }

    fn cli_kind(&self) -> Option<CliKind> {
        match self.kind {
            ConnKind::Claude => Some(CliKind::ClaudeCode),
            ConnKind::Ollama => Some(CliKind::Ollama),
            ConnKind::Codex => Some(CliKind::Codex),
            ConnKind::Antigravity => Some(CliKind::Antigravity),
            ConnKind::Api => None,
        }
    }

    fn model(&self) -> Option<&str> {
        self.model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
    }

    /// 服务名称，例如 `Claude Code`、`DeepSeek`。
    pub fn service(&self) -> String {
        match self.cli_kind() {
            Some(kind) => kind.display_name().into(),
            None => self
                .provider
                .clone()
                .filter(|p| !p.trim().is_empty())
                .or_else(|| self.base_url.as_deref().and_then(url_host))
                .unwrap_or_else(|| "API".into()),
        }
    }

    /// 界面上显示的名称，例如 `Ollama · qwen3`。
    pub fn label(&self) -> String {
        match self.model() {
            Some(m) => format!("{} · {m}", self.service()),
            None => self.service(),
        }
    }

    /// 设置文件中区分连接的标识（按连接记录“自动分析”），例如 `claude`、`ollama:qwen3`。
    pub fn connection_key(&self) -> String {
        let base = match self.cli_kind() {
            Some(kind) => kind.default_program().to_string(),
            None => format!(
                "api:{}",
                self.base_url.as_deref().unwrap_or_default().trim()
            ),
        };
        match self.model() {
            Some(m) => format!("{base}:{m}"),
            None => base,
        }
    }

    /// 来信内容是否会离开这台电脑。Ollama 的云端模型名以 `-cloud` 或 `:cloud` 结尾。
    pub fn is_cloud(&self) -> bool {
        match self.kind {
            ConnKind::Ollama => self
                .model()
                .is_some_and(|m| m.ends_with("-cloud") || m.ends_with(":cloud")),
            ConnKind::Api => !self.base_url.as_deref().is_some_and(is_loopback),
            ConnKind::Claude | ConnKind::Codex | ConnKind::Antigravity => true,
        }
    }

    /// 是否按订阅套餐登录（使用受服务商条款约束）。Antigravity 用 Google 账号登录，按订阅处理。
    pub fn uses_subscription(&self) -> bool {
        match self.kind {
            ConnKind::Claude | ConnKind::Codex => !self.api_key_login,
            ConnKind::Antigravity => true,
            ConnKind::Ollama | ConnKind::Api => false,
        }
    }

    /// 处理位置的说明。
    pub fn location(&self) -> &'static str {
        if self.is_cloud() {
            tr("云端", "Cloud")
        } else {
            tr("本机", "On this computer")
        }
    }

    /// API 密钥在系统凭据管理器中的名称。
    fn secret_key(&self) -> String {
        format!("ai-api-key:{}", self.id)
    }

    /// 建立后端。API 连接在这里从系统凭据管理器读取密钥，应在后台线程调用。
    pub fn backend(&self, allow_unverified: bool) -> Result<Box<dyn Backend>, AiError> {
        if let Some(kind) = self.cli_kind() {
            let mut config = CliConfig::new(kind);
            config.model = self.model().map(str::to_string);
            config.effort = self.effort;
            config.program = self.program.clone();
            config.login = if self.api_key_login {
                Login::ApiKey
            } else {
                Login::Subscription
            };
            config.allow_unverified = allow_unverified;
            return Ok(Box::new(CliBackend::new(config)?));
        }
        let key = self.api_key()?;
        Ok(Box::new(ApiBackend::new(self.api_config(key))?))
    }

    /// 从系统凭据管理器读取 API 密钥；连接不需要密钥时为 `None`。
    fn api_key(&self) -> Result<Option<String>, AiError> {
        if !self.has_api_key {
            return Ok(None);
        }
        let key = KeyringStore.get(&self.secret_key()).map_err(|e| {
            AiError::Config(t!("无法读取 API 密钥：{e}", "Cannot read the API key: {e}"))
        })?;
        if key.is_none() {
            return Err(AiError::Config(
                tr("系统凭据管理器中找不到这个连接的 API 密钥，请在“设置 › AI 设置”中重新添加", "The API key for this connection is missing from the system credential store. Add it again in Settings › AI")
                    .into(),
            ));
        }
        Ok(key)
    }

    /// 从服务商读取可用的模型。会读取密钥并联网，应在后台线程调用。
    pub fn api_models(&self) -> Result<Vec<ApiModel>, AiError> {
        let key = self.api_key()?;
        ai::api::list_models(self.base_url.as_deref().unwrap_or_default(), key.as_deref())
    }

    fn api_config(&self, api_key: Option<String>) -> ApiConfig {
        let mut config = ApiConfig::new(
            self.base_url.clone().unwrap_or_default(),
            self.model().unwrap_or_default(),
        );
        config.effort = self.effort;
        config.api_key = api_key;
        config.provider = self.provider.clone();
        config
    }
}

impl Settings {
    /// 保存的当前连接；没有保存时为 `None`。
    pub fn current_ai(&self) -> Option<AiConnection> {
        let id = self.ai_current.as_deref()?;
        self.ai_connections.iter().find(|c| c.id == id).cloned()
    }
}

/// API 接口的常用服务：名称、地址、默认模型。
/// 默认选各家响应快的模型（2026 年 12 月的官方文档），可以在界面中读取列表后更换。
const PRESETS: &[(&str, &str, &str)] = &[
    (
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "gemini-helium",
    ),
    ("OpenAI", "https://api.openai.com/v1", "gpt-6-luna"),
    ("Claude", "https://api.anthropic.com/v1", "claude-haiku-5-5"),
    ("DeepSeek", "https://api.deepseek.com", "deepseek-flash"),
    (
        "通义千问",
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "qwen3.8-flash",
    ),
    ("Kimi", "https://api.moonshot.cn/v1", "kimi-k3.1-pro"),
    (
        "智谱 GLM",
        "https://open.bigmodel.cn/api/paas/v4",
        "glm-5.3-flash",
    ),
    (
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "openai/gpt-6-luna",
    ),
    ("本机 Ollama 接口", "http://localhost:11434/v1", "qwen3"),
    ("本机 LM Studio", "http://localhost:1234/v1", ""),
    ("自定义", "", ""),
];

/// 服务名称按界面语言显示（`PRESETS` 中保存简体中文名称）。
fn preset_label(name: &'static str) -> &'static str {
    match name {
        "通义千问" => tr("通义千问", "Qwen (Alibaba Cloud)"),
        "智谱 GLM" => tr("智谱 GLM", "Zhipu GLM"),
        "本机 Ollama 接口" => tr("本机 Ollama 接口", "Ollama on this computer"),
        "本机 LM Studio" => tr("本机 LM Studio", "LM Studio on this computer"),
        "自定义" => tr("自定义", "Custom"),
        other => other,
    }
}

/// 在后台线程运行阻塞调用，结果回到界面。
pub(crate) async fn background<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.await.ok()
}

fn store(connections: &[AiConnection], current: &AiConnection) -> Result<(), String> {
    let mut settings = Settings::load();
    settings.ai_connections = connections.to_vec();
    settings.ai_current = Some(current.id.clone());
    settings
        .save()
        .map_err(|e| t!("无法保存设置：{e}", "Cannot save settings: {e}"))
}

/// 用改过模型或思考强度的 `conn` 替换列表中的同一连接（还没有保存过时加入列表）。
fn replaced(connections: &[AiConnection], conn: &AiConnection) -> Vec<AiConnection> {
    let mut list = connections.to_vec();
    match list.iter_mut().find(|c| c.id == conn.id) {
        Some(slot) => *slot = conn.clone(),
        None => list.push(conn.clone()),
    }
    list
}

/// 保存改过模型的连接。“自动分析”按连接和模型记录，换模型后沿用原来的选择。
fn store_changed(
    connections: &[AiConnection],
    current: &AiConnection,
    old_key: &str,
    new_key: &str,
) -> Result<(), String> {
    let mut settings = Settings::load();
    settings.ai_connections = connections.to_vec();
    settings.ai_current = Some(current.id.clone());
    if let Some(auto) = settings.auto_analyze.get(old_key).copied() {
        settings.auto_analyze.insert(new_key.to_string(), auto);
    }
    settings
        .save()
        .map_err(|e| t!("无法保存设置：{e}", "Cannot save settings: {e}"))
}

/// Ollama 模型下拉框中“其他（手动填写）”一项的值。
const CUSTOM_MODEL: &str = "__custom__";

/// 设置窗口中的“AI 设置”一项。
#[component]
pub fn AiSettingsPanel(
    /// 正在保存或删除连接；设置窗口据此禁止关闭和切换设置项。
    busy: Signal<bool>,
) -> Element {
    let mut saved = use_signal(|| Settings::load().ai_connections);
    let mut error = use_signal(|| None::<String>);
    let mut busy = busy;

    // 表单
    let mut kind = use_signal(|| ConnKind::Ollama);
    let mut model = use_signal(String::new);
    let mut api_key_login = use_signal(|| false);
    let mut program = use_signal(String::new);
    let mut preset = use_signal(|| 0usize);
    let mut provider = use_signal(|| PRESETS[0].0.to_string());
    let mut base_url = use_signal(|| PRESETS[0].1.to_string());
    let mut api_key = use_signal(String::new);
    let mut effort = use_signal(|| None::<Effort>);
    // 用填写的密钥读到的模型；换服务、地址或密钥后作废（`api_request` 加一，丢弃还没回来的结果）。
    let mut api_models = use_signal(|| None::<Result<Vec<ApiModel>, String>>);
    let mut api_loading = use_signal(|| false);
    let mut api_request = use_signal(|| 0u32);
    let mut ollama = use_signal(|| None::<Result<Vec<String>, String>>);
    let mut ollama_cloud = use_signal(|| None::<Result<Vec<String>, String>>);
    // 下拉框选了“其他（手动填写）”。
    let mut custom_model = use_signal(|| false);
    // 添加流程：None 显示连接列表；Some(None) 选择类型；Some(Some(kind)) 填写这一类型的连接。
    let mut adding = use_signal(|| None::<Option<ConnKind>>);

    // 本机模型（`ollama list`）和 Ollama Cloud 云端模型目录同时读取，互不等待。
    let mut load_ollama = move || {
        let path = Some(program.peek().trim().to_string())
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        ollama.set(None);
        ollama_cloud.set(None);
        let mut pick_first = move |models: &[String]| {
            if !*custom_model.peek()
                && model.peek().trim().is_empty()
                && let Some(first) = models.first()
            {
                model.set(first.clone());
            }
        };
        spawn(async move {
            let result = background(move || ai::cli::ollama_models(path.as_deref()))
                .await
                .unwrap_or_else(|| {
                    Err(AiError::Config(
                        tr(
                            "后台任务意外结束",
                            "The background task stopped unexpectedly",
                        )
                        .into(),
                    ))
                })
                .map_err(|e| e.to_string());
            if let Ok(models) = &result {
                pick_first(models);
            }
            ollama.set(Some(result));
        });
        spawn(async move {
            let result = background(ai::cli::ollama_cloud_models)
                .await
                .unwrap_or_else(|| {
                    Err(AiError::Config(
                        tr(
                            "后台任务意外结束",
                            "The background task stopped unexpectedly",
                        )
                        .into(),
                    ))
                })
                .map_err(|e| e.to_string());
            // 云端模型会把来信发到云端，不自动选，由用户在下拉框中明确选择。
            ollama_cloud.set(Some(result));
        });
    };
    // 换模型后，新模型不支持原来的思考强度时改选建议的强度。
    let mut set_api_model = move |name: String| {
        let list = api_efforts(&api_models.peek(), &base_url.peek(), &name);
        let keep = effort.peek().filter(|e| list.contains(e));
        effort.set(keep.or_else(|| suggested_effort(&list)));
        model.set(name);
    };
    let mut forget_api_models = move || {
        api_request += 1;
        api_loading.set(false);
        api_models.set(None);
        custom_model.set(false);
    };
    let mut load_api_models = move || {
        let url = base_url.peek().trim().to_string();
        let key = api_key.peek().trim().to_string();
        api_request += 1;
        let request = *api_request.peek();
        api_loading.set(true);
        api_models.set(None);
        spawn(async move {
            let result = background(move || ai::api::list_models(&url, Some(&key)))
                .await
                .unwrap_or_else(|| {
                    Err(AiError::Config(
                        tr(
                            "后台任务意外结束",
                            "The background task stopped unexpectedly",
                        )
                        .into(),
                    ))
                })
                .map_err(|e| e.to_string());
            if *api_request.peek() != request {
                return;
            }
            api_loading.set(false);
            // 保留已经填写的模型；还没填时选第一个。
            if let Ok(list) = &result {
                let chosen = model.peek().trim().to_string();
                let name = match list.first() {
                    Some(first) if chosen.is_empty() => first.id.clone(),
                    _ => chosen,
                };
                api_models.set(Some(result));
                set_api_model(name);
            } else {
                api_models.set(Some(result));
            }
        });
    };
    // 选了 Ollama 才读取模型列表：打开设置时不运行 ollama，也不访问 ollama.com。
    let mut start = move |k: ConnKind| {
        kind.set(k);
        error.set(None);
        custom_model.set(false);
        forget_api_models();
        model.set(match k {
            ConnKind::Ollama => match &*ollama.peek() {
                Some(Ok(local)) => local.first().cloned().unwrap_or_default(),
                _ => String::new(),
            },
            _ => String::new(),
        });
        if k == ConnKind::Api {
            set_api_model(PRESETS[*preset.peek()].2.to_string());
        }
        if k == ConnKind::Ollama && ollama.peek().is_none() && ollama_cloud.peek().is_none() {
            load_ollama();
        }
        adding.set(Some(Some(k)));
    };

    let mut switch_to = move |conn: AiConnection| {
        match store(&saved.peek(), &conn) {
            Ok(()) => error.set(None),
            Err(e) => error.set(Some(e)),
        }
        *CURRENT.write() = conn;
    };

    // 展开了“更换模型”的连接。
    let mut tuning = use_signal(|| None::<String>);
    let mut change_model = move |old: AiConnection, conn: AiConnection| {
        let list = replaced(&saved.peek(), &conn);
        let is_current = CURRENT.peek().id == conn.id;
        let current = if is_current {
            conn.clone()
        } else {
            CURRENT.peek().clone()
        };
        match store_changed(
            &list,
            &current,
            &old.connection_key(),
            &conn.connection_key(),
        ) {
            Ok(()) => {
                error.set(None);
                saved.set(list);
                if is_current {
                    *CURRENT.write() = conn;
                }
            }
            Err(e) => error.set(Some(e)),
        }
    };

    let remove = move |conn: AiConnection| {
        let list: Vec<AiConnection> = saved
            .peek()
            .iter()
            .filter(|c| c.id != conn.id)
            .cloned()
            .collect();
        busy.set(true);
        spawn(async move {
            if conn.has_api_key {
                let key = conn.secret_key();
                let _ = background(move || KeyringStore.delete(&key)).await;
            }
            match store(&list, &CURRENT.peek()) {
                Ok(()) => saved.set(list),
                Err(e) => error.set(Some(e)),
            }
            busy.set(false);
        });
    };

    let add = move |event: FormEvent| {
        event.prevent_default();
        let k = kind();
        let mut conn = AiConnection::cli(k);
        conn.id = uuid::Uuid::new_v4().simple().to_string();
        conn.model = Some(model.peek().trim().to_string()).filter(|m| !m.is_empty());
        conn.program = Some(program.peek().trim().to_string())
            .filter(|p| !p.is_empty() && k != ConnKind::Api)
            .map(PathBuf::from);
        let key = api_key.peek().trim().to_string();
        match k {
            ConnKind::Claude => conn.api_key_login = api_key_login(),
            ConnKind::Ollama if conn.model.is_none() => {
                error.set(Some(
                    tr(
                        "请选择或填写 Ollama 模型，例如 qwen3",
                        "Choose or enter an Ollama model, for example qwen3",
                    )
                    .into(),
                ));
                return;
            }
            ConnKind::Api => {
                conn.base_url = Some(base_url.peek().trim().to_string());
                conn.effort = effort();
                conn.provider = Some(provider.peek().trim().to_string()).filter(|p| !p.is_empty());
                if let Err(e) = ApiBackend::new(conn.api_config(Some(key.clone()))) {
                    error.set(Some(e.to_string()));
                    return;
                }
                if key.is_empty() && conn.is_cloud() {
                    error.set(Some(tr("请填写 API 密钥", "Enter an API key").into()));
                    return;
                }
            }
            _ => {}
        }
        busy.set(true);
        error.set(None);
        spawn(async move {
            if conn.kind == ConnKind::Api && !key.is_empty() {
                conn.has_api_key = true;
                let name = conn.secret_key();
                let saved_key = background(move || KeyringStore.set(&name, &key)).await;
                match saved_key {
                    Some(Ok(())) => {}
                    Some(Err(e)) => {
                        error.set(Some(t!(
                            "无法把 API 密钥存入系统凭据管理器：{e}",
                            "Cannot store the API key in the system credential store: {e}"
                        )));
                        busy.set(false);
                        return;
                    }
                    None => {
                        error.set(Some(
                            tr(
                                "后台任务意外结束",
                                "The background task stopped unexpectedly",
                            )
                            .into(),
                        ));
                        busy.set(false);
                        return;
                    }
                }
            }
            let mut list = saved.peek().clone();
            list.push(conn.clone());
            match store(&list, &conn) {
                Ok(()) => {
                    saved.set(list);
                    *CURRENT.write() = conn;
                    api_key.set(String::new());
                    forget_api_models();
                    program.set(String::new());
                    adding.set(None);
                }
                Err(e) => error.set(Some(e)),
            }
            busy.set(false);
        });
    };

    // 自动分析保存在设置文件中，改动后加一，重新读取。
    let mut auto_saved = use_signal(|| 0u32);
    let current = CURRENT();
    let auto_on = {
        let _ = auto_saved();
        crate::ai_panel::auto_analyze(&current.connection_key())
    };
    let auto_key = current.connection_key();
    let mut set_auto = move |on: bool| {
        let mut stored = Settings::load();
        stored.auto_analyze.insert(auto_key.clone(), on);
        match stored.save() {
            Ok(()) => error.set(None),
            Err(e) => error.set(Some(t!("无法保存设置：{e}", "Cannot save settings: {e}"))),
        }
        auto_saved += 1;
    };
    // 当前连接没有保存过（默认的 Claude Code 或命令行参数指定）时也列出来。
    let mut entries = saved();
    if !entries.iter().any(|c| c.id == current.id) {
        entries.insert(0, current.clone());
    }
    let unsaved_id = (!saved.read().iter().any(|c| c.id == current.id)).then(|| current.id.clone());
    let local_models = match ollama() {
        Some(Ok(m)) => m,
        _ => Vec::new(),
    };
    // 已经拉取到本机的云端模型只列在“本机”一组。
    let cloud_models: Vec<String> = match ollama_cloud() {
        Some(Ok(m)) => m
            .into_iter()
            .filter(|c| !local_models.contains(c))
            .collect(),
        _ => Vec::new(),
    };
    let model_now = model().trim().to_string();
    let listed = local_models.contains(&model_now) || cloud_models.contains(&model_now);
    let no_list = local_models.is_empty() && cloud_models.is_empty();
    let manual_model = custom_model() || no_list || (!listed && !model_now.is_empty());
    let api_listed: Vec<String> = match &*api_models.read() {
        Some(Ok(list)) => list.iter().map(|m| m.id.clone()).collect(),
        _ => Vec::new(),
    };
    let api_effort_list = api_efforts(&api_models.read(), &base_url.read(), &model_now);
    let custom_url = PRESETS[preset()].1.is_empty();
    let mut back = move || {
        error.set(None);
        adding.set(match adding() {
            Some(Some(_)) => Some(None),
            _ => None,
        });
    };

    let Some(step) = adding() else {
        return rsx! {
            p { class: "ai-note settings-intro", {tr("选择用哪个 AI 分析来信和起草回信。有 API 密钥时用 API 直连，通常更快；没有就用这台电脑上的命令行工具。切换后对下一次分析生效。", "Choose which AI analyzes incoming mail and drafts replies. With an API key, connecting directly is usually faster; without one, use a command-line tool on this computer. A change applies from the next analysis.")} }
            div { class: "settings-cards",
                for conn in entries {
                    div { class: if conn.id == current.id { "settings-card current" } else { "settings-card" }, key: "{conn.id}",
                        div { class: "card-main",
                            span { class: "card-avatar", aria_hidden: "true", Glyph { icon: kind_icon(conn.kind) } }
                            span { class: "card-text",
                                strong { "{conn.label()}" }
                                small {
                                    "{conn.location()}"
                                    if let Some(e) = conn.effort { {t!(" · 思考强度：{}", " · effort: {}", crate::ai_model::effort_short(e))} }
                                    if conn.uses_subscription() { {tr(" · 订阅套餐登录", " · subscription sign-in")} }
                                    if conn.has_api_key { {tr(" · API 密钥", " · API key")} }
                                    if conn.kind == ConnKind::Claude && conn.api_key_login { {tr(" · API 密钥登录", " · API key sign-in")} }
                                    if unsaved_id.as_deref() == Some(conn.id.as_str()) { {tr(" · 默认", " · default")} }
                                }
                            }
                            if conn.id == current.id {
                                span { class: "card-badge", {tr("正在使用", "In use")} }
                            } else {
                                button { class: "ghost small", disabled: busy(), onclick: {
                                    let c = conn.clone();
                                    move |_| switch_to(c.clone())
                                }, {tr("使用", "Use")} }
                            }
                        }
                        div { class: "card-actions",
                            if crate::ai_model::can_change(conn.kind) {
                                button { class: "link-button", disabled: busy(),
                                    aria_label: t!("更换 {} 的模型", "Change the model for {}", conn.label()),
                                    aria_expanded: if tuning().as_deref() == Some(conn.id.as_str()) { "true" } else { "false" },
                                    onclick: {
                                        let id = conn.id.clone();
                                        move |_| {
                                            let open = tuning.peek().as_deref() == Some(id.as_str());
                                            tuning.set((!open).then(|| id.clone()));
                                        }
                                    }, if crate::ai_model::has_effort(&conn) { {tr("更换模型和思考强度", "Change model and effort")} } else { {tr("更换模型", "Change model")} } }
                            }
                            if conn.id != current.id && unsaved_id.as_deref() != Some(conn.id.as_str()) {
                                button { class: "link-button disconnect-trigger", disabled: busy(),
                                    aria_label: t!("删除 {}", "Remove {}", conn.label()),
                                    onclick: {
                                        let c = conn.clone();
                                        let mut remove = remove;
                                        move |_| remove(c.clone())
                                    }, {tr("删除", "Remove")} }
                            }
                        }
                        if tuning().as_deref() == Some(conn.id.as_str()) {
                            crate::ai_model::ModelSettings { conn: conn.clone(), disabled: busy(),
                                on_change: {
                                    let old = conn.clone();
                                    move |next| change_model(old.clone(), next)
                                } }
                        }
                    }
                }
                if !saved.read().iter().any(|c| c.kind == ConnKind::Claude) && current.kind != ConnKind::Claude {
                    div { class: "settings-card",
                        div { class: "card-main",
                            span { class: "card-avatar", aria_hidden: "true", Glyph { icon: Icon::Terminal } }
                            span { class: "card-text", strong { "Claude Code" } small { {tr("云端 · 默认", "Cloud · default")} } }
                            button { class: "ghost small", disabled: busy(), onclick: move |_| switch_to(AiConnection::default()), {tr("使用", "Use")} }
                        }
                    }
                }
                button { class: "add-card", disabled: busy(), onclick: move |_| { error.set(None); adding.set(Some(None)); },
                    Glyph { icon: Icon::Plus }
                    {tr("添加 AI 连接", "Add AI connection")}
                }
            }
            div { class: "settings-option",
                label { class: "settings-check",
                    input { r#type: "checkbox", checked: auto_on, onchange: move |e| set_auto(e.checked()) }
                    {t!("选中收到的邮件时自动用 {} 分析", "Analyze received messages with {} as soon as you select them", current.label())}
                }
                p { class: "ai-note",
                    {tr("关闭时（默认）在邮件上点“AI 分析”才分析。", "When off (the default), a message is analyzed only when you click Analyze on it.")}
                    if current.is_cloud() {
                        {tr(" 开启后，每封选中的来信都会发给云端服务。", " When on, every received message you select is sent to a cloud service.")}
                    } else {
                        {tr(" 本机模型分析，内容不离开这台电脑。", " A local model does the analysis; nothing leaves this computer.")}
                    }
                    if current.uses_subscription() {
                        {t!(" 这个连接按订阅套餐登录，使用受服务商条款约束：自动分析每封来信可能超出“个人正常使用”的范围。{APP_NAME} 不读取任何登录凭据。", " This connection signs in with a subscription plan and is subject to the provider's terms: analyzing every message automatically may go beyond \"normal individual use\". {APP_NAME} never reads your sign-in credentials.")}
                    }
                }
            }
            if let Some(e) = error() {
                div { class: "ai-error", role: "alert", "{e}" }
            }
        };
    };

    let title = match step {
        None => tr("添加 AI 连接", "Add AI connection").to_owned(),
        Some(ConnKind::Api) => tr("用 API 密钥连接", "Connect with an API key").to_owned(),
        Some(k) => t!("添加 {}", "Add {}", kind_name(k)),
    };
    rsx! {
        div { class: "flow",
            div { class: "flow-head",
                button { class: "ghost small icon-button", r#type: "button", disabled: busy(),
                    aria_label: tr("返回", "Back"), onclick: move |_| back(),
                    Glyph { icon: Icon::Back } }
                h4 { "{title}" }
            }
            match step {
                None => rsx! {
                    p { class: "ai-note", {tr("选择 AI 的类型：", "Choose the kind of AI:")} }
                    div { class: "choice-list",
                        for k in [ConnKind::Api, ConnKind::Claude, ConnKind::Antigravity, ConnKind::Ollama] {
                            button { class: "choice-card", r#type: "button", key: "{k:?}",
                                aria_label: kind_name(k), aria_describedby: "ai-kind-{k:?}",
                                onclick: move |_| start(k),
                                span { class: "choice-badge", aria_hidden: "true", Glyph { icon: kind_icon(k) } }
                                span { class: "choice-text",
                                    strong { "{kind_name(k)}" }
                                    span { id: "ai-kind-{k:?}", "{kind_summary(k)}" }
                                }
                            }
                        }
                    }
                },
                Some(k) => rsx! {
                    form { class: "flow-form", onsubmit: add,
                        fieldset { disabled: busy(),
                            legend { class: "visually-hidden", "{kind_name(k)}" }
                            match k {
                                ConnKind::Ollama => rsx! {
                                    if !no_list && !crate::platform::WEBVIEW {
                                        div { class: "field-label", {tr("模型", "Model")} }
                                        crate::platform::NativeSelect {
                                            label: tr("选择模型…", "Choose a model…"),
                                            selected: if manual_model { CUSTOM_MODEL.to_owned() } else if listed { model_now.clone() } else { String::new() },
                                            options: local_models.iter().map(|m| (m.clone(), m.clone()))
                                                .chain(cloud_models.iter().filter(|m| !local_models.contains(m))
                                                    .map(|m| (m.clone(), format!("{m} · Ollama Cloud"))))
                                                .chain(std::iter::once((CUSTOM_MODEL.to_owned(), tr("其他（手动填写）", "Other (enter a name)").to_owned())))
                                                .collect::<Vec<_>>(),
                                            on_select: move |v: String| {
                                                if v == CUSTOM_MODEL {
                                                    custom_model.set(true);
                                                } else {
                                                    custom_model.set(false);
                                                    model.set(v);
                                                }
                                            },
                                        }
                                    }
                                    if !no_list && crate::platform::WEBVIEW {
                                        label { {tr("模型", "Model")}
                                            select {
                                                onchange: move |e| {
                                                    let v = e.value();
                                                    if v.is_empty() {
                                                        return;
                                                    }
                                                    if v == CUSTOM_MODEL {
                                                        custom_model.set(true);
                                                    } else {
                                                        custom_model.set(false);
                                                        model.set(v);
                                                    }
                                                },
                                                option { value: "", disabled: true, selected: !manual_model && !listed,
                                                    {tr("请选择模型…", "Choose a model…")} }
                                                if !local_models.is_empty() {
                                                    optgroup { label: tr("本机已下载", "Downloaded to this computer"),
                                                        for m in local_models.clone() {
                                                            option { key: "local-{m}", value: "{m}",
                                                                selected: !manual_model && m == model_now, "{m}" }
                                                        }
                                                    }
                                                }
                                                if !cloud_models.is_empty() {
                                                    optgroup { label: tr("Ollama Cloud 云端模型", "Ollama Cloud models"),
                                                        for m in cloud_models.clone() {
                                                            option { key: "cloud-{m}", value: "{m}",
                                                                selected: !manual_model && m == model_now, "{m}" }
                                                        }
                                                    }
                                                }
                                                option { value: CUSTOM_MODEL, selected: manual_model, {tr("其他（手动填写）", "Other (enter a name)")} }
                                            }
                                        }
                                    }
                                    if manual_model {
                                        label { if no_list { {tr("模型", "Model")} } else { {tr("模型名称", "Model name")} }
                                            input { required: true, placeholder: tr("例如 qwen3 或 gpt-oss:120b-cloud", "e.g. qwen3 or gpt-oss:120b-cloud"),
                                                value: "{model}", oninput: move |e| model.set(e.value()) }
                                        }
                                    }
                                    if model_now.ends_with("-cloud") || model_now.ends_with(":cloud") {
                                        p { class: "flow-hint", {tr(
                                            "这是 Ollama Cloud 云端模型：来信内容会发到云端处理，使用前需在终端运行 ollama signin 登录。",
                                            "This is an Ollama Cloud model: your mail is sent to the cloud. Run ollama signin in a terminal before using it.",
                                        )} }
                                    }
                                    div { class: "ai-note",
                                        match ollama() {
                                            None => rsx! { {tr("正在读取本机已下载的模型…", "Reading the models on this computer…")} },
                                            Some(Ok(m)) if m.is_empty() => rsx! { {tr("本机还没有下载模型（可在终端运行 ollama pull qwen3）。", "No models downloaded yet (run ollama pull qwen3 in a terminal).")} },
                                            Some(Ok(m)) => rsx! { {t!("本机已下载 {} 个模型。", "{} models downloaded to this computer.", m.len())} },
                                            Some(Err(e)) => rsx! { {t!("无法读取本机模型：{e}", "Cannot read local models: {e}")} },
                                        }
                                        " "
                                        match ollama_cloud() {
                                            None => rsx! { {tr("正在从 ollama.com 获取云端模型列表…", "Fetching the cloud model list from ollama.com…")} },
                                            Some(Ok(m)) => rsx! { {t!("Ollama Cloud 提供 {} 个云端模型。", "Ollama Cloud offers {} models.", m.len())} },
                                            Some(Err(e)) => rsx! { {t!("无法获取 Ollama Cloud 模型列表：{e}", "Cannot fetch the Ollama Cloud model list: {e}")} },
                                        }
                                        " "
                                        button { r#type: "button", class: "link-button", onclick: move |_| load_ollama(), {tr("刷新", "Refresh")} }
                                    }
                                },
                                ConnKind::Api => rsx! {
                                    div { class: "field-label", id: "api-provider-label", {tr("服务", "Provider")} }
                                    div { class: "choice-list grid", role: "radiogroup", aria_labelledby: "api-provider-label",
                                        for (i, (name, _, _)) in PRESETS.iter().enumerate() {
                                            button { key: "{i}", r#type: "button", role: "radio",
                                                class: if i == preset() { "choice-card compact selected" } else { "choice-card compact" },
                                                aria_checked: if i == preset() { "true" } else { "false" },
                                                onclick: move |_| {
                                                    preset.set(i);
                                                    let (name, url, example) = PRESETS[i];
                                                    provider.set(if url.is_empty() { String::new() } else { preset_label(name).to_string() });
                                                    base_url.set(url.to_string());
                                                    // 密钥只属于一家服务，不带到另一家。
                                                    api_key.set(String::new());
                                                    error.set(None);
                                                    forget_api_models();
                                                    effort.set(None);
                                                    set_api_model(example.to_string());
                                                },
                                                {preset_label(name)}
                                            }
                                        }
                                    }
                                    if custom_url {
                                        label { {tr("接口地址", "Base URL")}
                                            input { required: true, placeholder: "https://…/v1", value: "{base_url}", spellcheck: false,
                                                oninput: move |e| { base_url.set(e.value()); forget_api_models(); let name = model(); set_api_model(name); } }
                                        }
                                    }
                                    label { {tr("API 密钥", "API key")}
                                        input { r#type: "password", autocomplete: "off", value: "{api_key}",
                                            placeholder: if is_loopback(&base_url()) { tr("本机服务通常不需要", "Usually not needed for local services") } else { "sk-…" },
                                            oninput: move |e| { api_key.set(e.value()); forget_api_models(); } }
                                    }
                                    p { class: "ai-note", {tr("API 密钥只存入系统凭据管理器。按量计费，费用与服务商直接结算。", "The API key is stored only in the system credential store. Usage is billed by the provider directly.")} }
                                    if api_listed.is_empty() || custom_model() {
                                        label { {tr("模型", "Model")}
                                            input { required: true, placeholder: tr("模型名称", "Model name"), value: "{model}", spellcheck: false,
                                                oninput: move |e| set_api_model(e.value()) }
                                        }
                                    } else {
                                        div { class: "field-label", {tr("模型", "Model")} }
                                        crate::ai_model::Picker { label: tr("模型", "Model"), disabled: busy(),
                                            options: api_model_options(&api_listed, &model_now),
                                            selected: model_now.clone(),
                                            on_select: move |v: String| if v == CUSTOM_MODEL {
                                                custom_model.set(true);
                                            } else {
                                                set_api_model(v);
                                            } }
                                    }
                                    div { class: "ai-note",
                                        if api_loading() {
                                            {tr("正在读取可用的模型…", "Reading the available models…")}
                                        } else {
                                            match &*api_models.read() {
                                                None => rsx! {},
                                                Some(Ok(list)) => rsx! { {t!("共 {} 个可用的模型。 ", "{} models available. ", list.len())} },
                                                Some(Err(e)) => rsx! { {t!("无法读取模型列表，可以手动填写：{e} ", "Cannot read the model list; enter a name instead: {e} ")} },
                                            }
                                            button { r#type: "button", class: "link-button",
                                                disabled: api_key().trim().is_empty() && !is_loopback(&base_url()),
                                                onclick: move |_| { custom_model.set(false); load_api_models(); },
                                                {tr("读取模型列表", "List models")} }
                                        }
                                    }
                                    if !api_effort_list.is_empty() {
                                        div { class: "field-label", {tr("思考强度", "Thinking effort")} }
                                        crate::ai_model::Picker { label: tr("思考强度", "Thinking effort"), disabled: busy(),
                                            options: std::iter::once((String::new(), tr("默认", "Default").to_string()))
                                                .chain(api_effort_list.iter().map(|e| (e.as_str().to_string(), crate::ai_model::effort_name(*e).to_string())))
                                                .collect::<Vec<_>>(),
                                            selected: effort().map(|e| e.as_str().to_string()).unwrap_or_default(),
                                            on_select: {
                                                let list = api_effort_list.clone();
                                                move |v: String| effort.set(list.iter().copied().find(|e| e.as_str() == v))
                                            } }
                                        p { class: "ai-note", {tr("思考越少，回复越快。", "Less thinking means faster replies.")} }
                                    }
                                    if !custom_url {
                                        details { class: "advanced",
                                            summary { {tr("高级选项", "Advanced options")} }
                                            label { {tr("接口地址", "Base URL")}
                                                input { placeholder: "https://…/v1", value: "{base_url}", spellcheck: false,
                                                    oninput: move |e| { base_url.set(e.value()); forget_api_models(); let name = model(); set_api_model(name); } }
                                            }
                                        }
                                    }
                                },
                                ConnKind::Antigravity => rsx! {
                                    label { {tr("模型（可选）", "Model (optional)")}
                                        input { placeholder: tr("留空使用 agy 的默认模型；可在终端运行 agy models 查看", "Leave empty for the agy default; run agy models in a terminal to see the list"), value: "{model}", spellcheck: false,
                                            oninput: move |e| model.set(e.value()) }
                                    }
                                    p { class: "ai-note", {tr(
                                        "需要先安装 Antigravity CLI，并在终端运行一次 agy 用 Google 账号登录。每次调用都禁止它执行命令、读写文件和调用 MCP 工具；使用受 Google 服务条款约束。",
                                        "Install the Antigravity CLI and run agy once in a terminal to sign in with your Google account. Each call blocks it from running commands, reading or writing files and calling MCP tools. Use is subject to Google's terms.",
                                    )} }
                                },
                                _ => rsx! {
                                    div { class: "field-label", id: "claude-login-label", {tr("登录方式", "Sign-in method")} }
                                    div { class: "segmented", role: "radiogroup", aria_labelledby: "claude-login-label",
                                        for (key_login, text) in [(false, tr("订阅套餐（Pro、Max 等）", "Subscription (Pro, Max, …)")), (true, tr("API 密钥（按量计费）", "API key (pay as you go)"))] {
                                            button { key: "{key_login}", r#type: "button", role: "radio",
                                                class: if api_key_login() == key_login { "active" } else { "" },
                                                aria_checked: if api_key_login() == key_login { "true" } else { "false" },
                                                onclick: move |_| api_key_login.set(key_login),
                                                "{text}" }
                                        }
                                    }
                                    label { {tr("模型（可选）", "Model (optional)")}
                                        input { placeholder: tr("留空使用 Claude Code 的默认模型，例如 sonnet", "Leave empty for the Claude Code default, e.g. sonnet"), value: "{model}",
                                            oninput: move |e| model.set(e.value()) }
                                    }
                                    p { class: "ai-note", {tr("需要先安装 Claude Code 并运行一次 claude 完成登录。订阅套餐的使用受服务商条款约束。", "Install Claude Code and run claude once to sign in. Subscription use is subject to the provider's terms.")} }
                                },
                            }
                            if k != ConnKind::Api {
                                details { class: "advanced", open: !program().trim().is_empty(),
                                    summary { {tr("高级选项", "Advanced options")} }
                                    label { {tr("可执行文件", "Executable")}
                                        input { placeholder: tr("留空时在 PATH 中查找", "Leave empty to search PATH"), value: "{program}", spellcheck: false,
                                            oninput: move |e| program.set(e.value()) }
                                    }
                                }
                            }
                            div { class: "flow-actions",
                                button { r#type: "button", class: "ghost", onclick: move |_| { error.set(None); adding.set(None); }, {tr("取消", "Cancel")} }
                                button { r#type: "submit", class: "primary", if busy() { {tr("正在保存…", "Saving…")} } else { {tr("添加并使用", "Add and use")} } }
                            }
                        }
                    }
                },
            }
            if let Some(e) = error() {
                div { class: "ai-error", role: "alert", "{e}" }
            }
        }
    }
}

/// 可以选的思考强度：读到了模型列表时用列表里的，否则按服务商和模型名判断。
fn api_efforts(
    models: &Option<Result<Vec<ApiModel>, String>>,
    base_url: &str,
    model: &str,
) -> Vec<Effort> {
    let model = model.trim();
    match models {
        Some(Ok(list)) => list.iter().find(|m| m.id == model),
        _ => None,
    }
    .map_or_else(|| ai::api::efforts(base_url, model), |m| m.efforts.clone())
}

/// 模型下拉框的选项；已选的模型不在列表里时也列出来。
fn api_model_options(listed: &[String], chosen: &str) -> Vec<(String, String)> {
    let extra = (!chosen.is_empty() && !listed.iter().any(|m| m == chosen))
        .then(|| (chosen.to_string(), chosen.to_string()));
    extra
        .into_iter()
        .chain(listed.iter().map(|m| (m.clone(), m.clone())))
        .chain(std::iter::once((
            CUSTOM_MODEL.to_string(),
            tr("其他（手动填写）", "Other (enter a name)").to_string(),
        )))
        .collect()
}

fn kind_name(kind: ConnKind) -> &'static str {
    match kind {
        ConnKind::Claude => "Claude Code",
        ConnKind::Ollama => "Ollama",
        ConnKind::Api => tr("API 密钥", "API key"),
        ConnKind::Codex => "Codex",
        ConnKind::Antigravity => "Antigravity (agy)",
    }
}

fn kind_summary(kind: ConnKind) -> &'static str {
    match kind {
        ConnKind::Claude => tr(
            "使用本机安装的 Claude Code 命令行工具，按你的订阅套餐或 API 密钥登录。",
            "Uses the Claude Code command-line tool on this computer, signed in with your subscription or an API key.",
        ),
        ConnKind::Ollama => tr(
            "在这台电脑上运行开源模型，来信不离开本机；也可以使用 Ollama Cloud 云端模型。",
            "Runs open models on this computer, so your mail stays here. Ollama Cloud models are available too.",
        ),
        ConnKind::Api => tr(
            "有 API 密钥时选这个，通常最快。直连 Gemini、OpenAI、Claude、DeepSeek、通义千问、Kimi、OpenRouter 等服务，或本机的 LM Studio。",
            "Choose this if you have an API key; it is usually the fastest. Connects directly to Gemini, OpenAI, Claude, DeepSeek, Qwen, Kimi, OpenRouter and more, or LM Studio on this computer.",
        ),
        ConnKind::Antigravity => tr(
            "使用本机安装的 Google Antigravity 命令行工具（agy），用 Google 账号登录，由 Gemini 模型处理。",
            "Uses the Google Antigravity command-line tool (agy) on this computer, signed in with your Google account and powered by Gemini.",
        ),
        ConnKind::Codex => "",
    }
}

fn kind_icon(kind: ConnKind) -> Icon {
    match kind {
        ConnKind::Claude | ConnKind::Codex | ConnKind::Antigravity => Icon::Terminal,
        ConnKind::Ollama => Icon::Computer,
        ConnKind::Api => Icon::Globe,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_earlier_versions() {
        assert_eq!(AiConnection::default().connection_key(), "claude");
        let mut ollama = AiConnection::cli(ConnKind::Ollama);
        ollama.model = Some("qwen3".into());
        assert_eq!(ollama.connection_key(), "ollama:qwen3");
        assert!(!ollama.is_cloud());
        ollama.model = Some("gpt-oss:120b-cloud".into());
        assert!(ollama.is_cloud());
        assert_eq!(ollama.label(), "Ollama · gpt-oss:120b-cloud");
    }

    #[test]
    fn antigravity_connection() {
        let mut agy = AiConnection::cli(ConnKind::Antigravity);
        assert_eq!(agy.connection_key(), "agy");
        assert_eq!(agy.label(), "Antigravity");
        assert!(agy.is_cloud());
        assert!(agy.uses_subscription());
        agy.model = Some("gemini-3-flash".into());
        assert_eq!(agy.connection_key(), "agy:gemini-3-flash");
        let text = serde_json::to_string(&agy).unwrap();
        assert!(text.contains(r#""kind":"antigravity""#));
        assert!(agy.backend(false).is_ok());
    }

    #[test]
    fn api_connection_location_and_label() {
        let mut api = AiConnection::cli(ConnKind::Api);
        api.base_url = Some("https://api.deepseek.com/v1".into());
        api.model = Some("deepseek-chat".into());
        assert!(api.is_cloud());
        assert!(!api.uses_subscription());
        assert_eq!(api.label(), "api.deepseek.com · deepseek-chat");
        api.provider = Some("DeepSeek".into());
        assert_eq!(api.label(), "DeepSeek · deepseek-chat");
        assert_eq!(
            api.connection_key(),
            "api:https://api.deepseek.com/v1:deepseek-chat"
        );
        api.base_url = Some("http://localhost:11434/v1".into());
        assert!(!api.is_cloud());
    }

    #[test]
    fn effort_is_optional_and_replacing_keeps_order() {
        let old: AiConnection =
            serde_json::from_str(r#"{"id":"a","kind":"antigravity","model":"gemini-4-neon"}"#)
                .unwrap();
        assert_eq!(old.effort, None);
        let mut new = old.clone();
        new.effort = Some(Effort::Low);
        let text = serde_json::to_string(&new).unwrap();
        assert!(text.contains(r#""effort":"low""#));
        assert_eq!(serde_json::from_str::<AiConnection>(&text).unwrap(), new);
        let other = AiConnection::default();
        assert_eq!(
            replaced(&[old, other.clone()], &new),
            vec![new.clone(), other.clone()]
        );
        assert_eq!(
            replaced(std::slice::from_ref(&other), &new),
            vec![other, new]
        );
    }

    #[test]
    fn saved_connections_round_trip() {
        let mut api = AiConnection::cli(ConnKind::Api);
        api.id = "x1".into();
        api.base_url = Some("https://api.openai.com/v1".into());
        api.model = Some("gpt-4.1-mini".into());
        let mut settings = Settings::default();
        settings.ai_connections.push(api.clone());
        settings.ai_current = Some("x1".into());
        let text = serde_json::to_string(&settings).unwrap();
        assert!(!text.contains("sk-"));
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.current_ai(), Some(api));
        assert_eq!(Settings::default().current_ai(), None);
    }

    #[test]
    fn api_presets_are_valid_and_effort_reaches_the_request() {
        for (name, url, model) in PRESETS
            .iter()
            .filter(|p| !p.1.is_empty() && !p.2.is_empty())
        {
            let mut conn = AiConnection::cli(ConnKind::Api);
            conn.base_url = Some((*url).into());
            conn.model = Some((*model).into());
            conn.effort = suggested_effort(&api_efforts(&None, url, model));
            assert_eq!(conn.effort.is_some(), !is_loopback(url), "{name}");
            let backend = ApiBackend::new(conn.api_config(None)).unwrap();
            assert_eq!(backend.config().effort, conn.effort);
            let text = serde_json::to_string(&conn).unwrap();
            assert_eq!(serde_json::from_str::<AiConnection>(&text).unwrap(), conn);
        }
    }

    #[test]
    fn chosen_model_stays_in_the_options() {
        let listed = vec!["a".to_string(), "b".to_string()];
        let ids = |chosen: &str| -> Vec<String> {
            api_model_options(&listed, chosen)
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        };
        assert_eq!(ids("b"), ["a", "b", CUSTOM_MODEL]);
        assert_eq!(ids("x"), ["x", "a", "b", CUSTOM_MODEL]);
    }
}
