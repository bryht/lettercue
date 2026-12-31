//! 用 API 密钥通过 HTTP 直连模型服务。
//!
//! OpenAI 兼容接口（`/chat/completions`）覆盖大多数服务：OpenAI、DeepSeek、OpenRouter、
//! Google Gemini、通义千问、Kimi，以及本机的 Ollama、LM Studio 等。
//! Claude 用自己的 Messages 接口（`/messages`）：它的 OpenAI 兼容层忽略思考强度，速度没法调。
//! 用户自带 API 密钥，按量计费，与服务商直接结算。
//!
//! 与 CLI 方式相比，这里只发出一次文本补全请求，模型没有任何工具可用；
//! 邮件内容只在请求正文中，并沿用同样的分隔符与输出校验。
//! API 密钥只放在请求头里，不会发往未加密的远程地址。

use crate::Backend;
use crate::cli::Effort;
use crate::error::AiError;
use crate::parse::extract_json;
use crate::prompt::Prompt;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::sync::LazyLock;
use std::time::Duration;

/// 所有请求共用，连续的请求（例如分批翻译）可以复用连接，不必每次重新握手。
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into()
});

/// 响应正文的上限。
const MAX_RESPONSE: u64 = 16 * 1024 * 1024;

/// Claude 接口必须给出输出上限；一批译文或一封回信远小于这个数。
const CLAUDE_MAX_TOKENS: u32 = 16_000;

/// 一个 API 连接的配置。
#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// 接口地址，例如 `https://api.openai.com/v1`。也可直接给出完整的 `.../chat/completions`。
    pub base_url: String,
    pub model: String,
    /// 思考强度；为空时由服务自己决定。能选哪些见 [`efforts`]。
    pub effort: Option<Effort>,
    /// 本机服务可以不需要密钥。
    pub api_key: Option<String>,
    pub timeout: Duration,
    /// 显示名称，例如 `DeepSeek`；为空时用接口的主机名。
    pub provider: Option<String>,
}

impl ApiConfig {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            effort: None,
            api_key: None,
            timeout: Duration::from_secs(180),
            provider: None,
        }
    }
}

/// 地址的协议与主机名。
fn split_url(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    Some((scheme, host))
}

/// 主机名，用于显示。
pub fn url_host(url: &str) -> Option<String> {
    split_url(url.trim())
        .map(|(_, h)| h.to_ascii_lowercase())
        .filter(|h| !h.is_empty())
}

/// 地址是否指向这台电脑（来信内容不离开本机）。
pub fn is_loopback(url: &str) -> bool {
    url_host(url).is_some_and(|h| {
        h == "localhost"
            || h.ends_with(".localhost")
            || h == "::1"
            || h.parse::<std::net::Ipv4Addr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

/// 各家服务在请求格式上的差别，按接口的主机名区分。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Service {
    Claude,
    OpenAi,
    Gemini,
    DeepSeek,
    Qwen,
    Kimi,
    Glm,
    OpenRouter,
    /// 其他 OpenAI 兼容服务：不知道怎样调思考强度，不发送相关参数。
    Other,
}

impl Service {
    fn of(url: &str) -> Self {
        // 用户特意填写了 `/chat/completions` 时按 OpenAI 兼容接口调用。
        let chat = url.trim().trim_end_matches('/').ends_with(CHAT_PATH);
        let host = url_host(url).unwrap_or_default();
        let is = |domain: &str| {
            host.strip_suffix(domain)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        };
        if is("anthropic.com") {
            if chat { Self::Other } else { Self::Claude }
        } else if is("openai.com") {
            Self::OpenAi
        } else if is("generativelanguage.googleapis.com") {
            Self::Gemini
        } else if is("deepseek.com") {
            Self::DeepSeek
        } else if is("aliyuncs.com") {
            Self::Qwen
        } else if is("moonshot.cn") || is("moonshot.ai") {
            Self::Kimi
        } else if is("bigmodel.cn") || is("z.ai") {
            Self::Glm
        } else if is("openrouter.ai") {
            Self::OpenRouter
        } else {
            Self::Other
        }
    }

    /// 把思考强度写进请求正文。
    fn apply_effort(self, body: &mut Value, effort: Effort) {
        let off = effort == Effort::Off;
        let level = if off { "none" } else { effort.as_str() };
        match self {
            Self::Claude if off => body["thinking"] = json!({ "type": "disabled" }),
            Self::Claude => body["output_config"] = json!({ "effort": level }),
            Self::DeepSeek if off => body["thinking"] = json!({ "type": "disabled" }),
            // 通义千问只能开关思考。
            Self::Qwen => body["enable_thinking"] = json!(!off),
            Self::OpenRouter => body["reasoning"] = json!({ "effort": level }),
            Self::OpenAi | Self::Gemini | Self::DeepSeek | Self::Kimi | Self::Glm => {
                body["reasoning_effort"] = json!(level);
            }
            Self::Other => {}
        }
    }
}

/// 这个接口上的模型可以选的思考强度，从快到慢；为空表示不能调。
///
/// 按 2026 年 12 月各家的文档。模型不接受时服务返回 400，[`ApiBackend`] 会去掉它重试。
pub fn efforts(base_url: &str, model: &str) -> Vec<Effort> {
    use Effort::{High, Low, Medium, Off};
    let model = model.trim();
    let has = |part: &str| model.contains(part);
    match Service::of(base_url) {
        Service::Claude if has("haiku-4") => vec![],
        Service::Claude if has("haiku") => vec![Off, Low, Medium, High],
        Service::OpenAi if has("gpt-4") || has("gpt-3") => vec![],
        Service::OpenAi if has("luna") || has("terra") => vec![Off, Low, Medium, High],
        Service::Claude | Service::OpenAi | Service::Gemini | Service::OpenRouter => {
            vec![Low, Medium, High]
        }
        Service::DeepSeek => vec![Off, Low, High],
        Service::Qwen => vec![Off],
        Service::Kimi | Service::Glm => vec![Low, High],
        Service::Other => vec![],
    }
}

/// 添加连接时默认选的思考强度：处理邮件不需要长时间思考，优先选“低”，只能开关时选“关闭”。
pub fn suggested_effort(efforts: &[Effort]) -> Option<Effort> {
    efforts
        .iter()
        .find(|e| **e == Effort::Low)
        .or_else(|| efforts.first())
        .copied()
}

/// 服务提供的一个模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiModel {
    pub id: String,
    pub efforts: Vec<Effort>,
}

/// 解析 `GET /models`：`{"data":[{"id":"…"}, …]}`，去掉明显不能用来处理文字的模型。
fn parse_models(value: &Value, base_url: &str) -> Vec<ApiModel> {
    const NOT_TEXT: &[&str] = &[
        "embed",
        "tts",
        "whisper",
        "transcribe",
        "audio",
        "realtime",
        "image",
        "dall-e",
        "imagen",
        "sora",
        "veo",
        "moderation",
        "rerank",
        "asr",
        ":batch",
    ];
    let mut models: Vec<ApiModel> = value["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            // Gemini 的名称可能带 `models/` 前缀。
            let id = m["id"].as_str()?.trim();
            let id = id.strip_prefix("models/").unwrap_or(id);
            if id.is_empty() || NOT_TEXT.iter().any(|w| id.contains(w)) {
                return None;
            }
            // OpenRouter 会列出每个模型支持的思考强度。
            let efforts = if Service::of(base_url) == Service::OpenRouter {
                let supported = m["reasoning"]["supported_efforts"].as_array();
                [
                    (Effort::Off, "none"),
                    (Effort::Low, "low"),
                    (Effort::Medium, "medium"),
                    (Effort::High, "high"),
                ]
                .into_iter()
                .filter(|(_, name)| supported.is_some_and(|s| s.iter().any(|v| v == name)))
                .map(|(e, _)| e)
                .collect()
            } else {
                efforts(base_url, id)
            };
            Some(ApiModel {
                id: id.to_string(),
                efforts,
            })
        })
        .collect();
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    models
}

const CHAT_PATH: &str = "/chat/completions";
const URL_HELP: (&str, &str) = (
    "接口地址应以 https:// 开头，例如 https://api.openai.com/v1",
    "The base URL must start with https://, for example https://api.openai.com/v1",
);

/// 检查接口地址；远程地址必须加密。
fn check_url(base: &str) -> Result<(), AiError> {
    let valid = split_url(base).is_some_and(|(scheme, host)| {
        !host.is_empty() && matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
    });
    if !valid {
        return Err(AiError::Config(
            mail_core::i18n::tr(URL_HELP.0, URL_HELP.1).into(),
        ));
    }
    let https = split_url(base).is_some_and(|(s, _)| s.eq_ignore_ascii_case("https"));
    if !https && !is_loopback(base) {
        return Err(AiError::Config(
            mail_core::i18n::tr(
                "远程接口必须使用 https://，以免来信内容和 API 密钥以明文传输",
                "Remote APIs must use https:// so your mail and API key aren't sent in plain text",
            )
            .into(),
        ));
    }
    Ok(())
}

/// 从服务商读取可用的模型。只发出一次带密钥的 GET 请求，不传入邮件内容；密钥不对时返回错误。
pub fn list_models(base_url: &str, api_key: Option<&str>) -> Result<Vec<ApiModel>, AiError> {
    let base = base_url.trim();
    check_url(base)?;
    let service = Service::of(base);
    let root = base.trim_end_matches('/');
    let root = root.strip_suffix(CHAT_PATH).unwrap_or(root);
    let mut url = format!("{root}/models");
    if service == Service::Claude {
        url.push_str("?limit=1000");
    }
    let tool = url_host(base).unwrap_or_default();
    let mut req = AGENT
        .get(&url)
        .config()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .header("Accept", "application/json");
    for (name, value) in auth_headers(service, api_key) {
        req = req.header(name, value);
    }
    let network = |e: ureq::Error| AiError::Network {
        tool: tool.clone(),
        detail: e.to_string(),
    };
    let mut resp = req.call().map_err(network)?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE)
        .read_to_string()
        .map_err(network)?;
    if !(200..300).contains(&status) {
        return Err(http_error(&tool, status, &text));
    }
    let value: Value = serde_json::from_str(&text).map_err(|_| {
        AiError::InvalidOutput(
            mail_core::i18n::tr("接口返回的不是 JSON", "The API did not return JSON").into(),
        )
    })?;
    Ok(parse_models(&value, base))
}

fn auth_headers(service: Service, api_key: Option<&str>) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    let key = api_key.map(str::trim).filter(|k| !k.is_empty());
    if service == Service::Claude {
        headers.push(("anthropic-version", "2023-06-01".to_string()));
        if let Some(key) = key {
            headers.push(("x-api-key", key.to_string()));
        }
    } else if let Some(key) = key {
        headers.push(("Authorization", format!("Bearer {key}")));
    }
    headers
}

/// 用 API 密钥直连模型服务的后端。
#[derive(Debug, Clone)]
pub struct ApiBackend {
    config: ApiConfig,
    service: Service,
    endpoint: String,
    name: String,
}

impl ApiBackend {
    pub fn new(config: ApiConfig) -> Result<Self, AiError> {
        let base = config.base_url.trim();
        check_url(base)?;
        if config.model.trim().is_empty() {
            return Err(AiError::Config(
                mail_core::i18n::tr("请填写模型名称", "Enter a model name").into(),
            ));
        }
        let trimmed = base.trim_end_matches('/');
        let service = Service::of(base);
        let path = match service {
            Service::Claude => "/messages",
            _ => CHAT_PATH,
        };
        let endpoint = if trimmed.ends_with(path) {
            trimmed.to_string()
        } else {
            format!("{trimmed}{path}")
        };
        let provider = config
            .provider
            .clone()
            .filter(|p| !p.trim().is_empty())
            .or_else(|| url_host(base))
            .unwrap_or_default();
        let name = format!("{provider} ({})", config.model.trim());
        Ok(Self {
            config,
            service,
            endpoint,
            name,
        })
    }

    pub fn config(&self) -> &ApiConfig {
        &self.config
    }

    /// 实际请求的地址。
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// 请求正文。单独拆出，便于检查。
    pub fn request_body(
        &self,
        prompt: &Prompt,
        stream: bool,
        json_mode: bool,
        effort: Option<Effort>,
    ) -> Value {
        let model = self.config.model.trim();
        let mut body = if self.service == Service::Claude {
            json!({
                "model": model,
                "max_tokens": CLAUDE_MAX_TOKENS,
                "system": prompt.system,
                "messages": [{ "role": "user", "content": prompt.user }],
                "stream": stream,
            })
        } else {
            json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": prompt.system },
                    { "role": "user", "content": prompt.user },
                ],
                "stream": stream,
            })
        };
        if json_mode && self.service != Service::Claude {
            // 提示词里已写明 JSON Schema；这里只要求输出 JSON 对象，兼容面最广。
            body["response_format"] = json!({ "type": "json_object" });
        }
        if let Some(effort) = effort {
            self.service.apply_effort(&mut body, effort);
        }
        body
    }

    /// 发出请求，返回成功的响应。有的服务或模型不支持 `response_format`，
    /// 或不支持选定的思考强度：参数被拒绝时逐个去掉再试。
    fn send(
        &self,
        prompt: &Prompt,
        stream: bool,
    ) -> Result<ureq::http::Response<ureq::Body>, AiError> {
        let mut json_mode = self.service != Service::Claude;
        let mut effort = self
            .config
            .effort
            .filter(|_| self.service != Service::Other);
        loop {
            let mut req = AGENT
                .post(&self.endpoint)
                .config()
                .timeout_global(Some(self.config.timeout))
                .build()
                .header("Content-Type", "application/json")
                .header(
                    "Accept",
                    if stream {
                        "text/event-stream"
                    } else {
                        "application/json"
                    },
                );
            for (name, value) in auth_headers(self.service, self.config.api_key.as_deref()) {
                req = req.header(name, value);
            }
            let body = self.request_body(prompt, stream, json_mode, effort);
            let mut resp = req.send_json(&body).map_err(|e| self.network_error(e))?;
            let status = resp.status().as_u16();
            if (200..300).contains(&status) {
                return Ok(resp);
            }
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            if !matches!(status, 400 | 422) || (!json_mode && effort.is_none()) {
                return Err(http_error(&self.name, status, &text));
            }
            let lower = text.to_ascii_lowercase();
            let about_effort = ["reasoning", "thinking", "effort"]
                .iter()
                .any(|w| lower.contains(w));
            if effort.is_some() && (about_effort || !json_mode) {
                effort = None;
            } else {
                json_mode = false;
            }
        }
    }

    fn network_error(&self, e: ureq::Error) -> AiError {
        match e {
            ureq::Error::Timeout(_) => AiError::Timeout {
                tool: self.name.clone(),
                timeout: self.config.timeout,
            },
            other => AiError::Network {
                tool: self.name.clone(),
                detail: other.to_string(),
            },
        }
    }

    fn parse_response(&self, text: &str) -> Result<Value, AiError> {
        let v: Value = serde_json::from_str(text).map_err(|_| {
            AiError::InvalidOutput(
                mail_core::i18n::tr("接口返回的不是 JSON", "The API did not return JSON").into(),
            )
        })?;
        if let Some(message) = error_message(&v) {
            return Err(AiError::Http {
                tool: self.name.clone(),
                status: 200,
                detail: message,
            });
        }
        self.check_stop(stop_reason(&v))?;
        let content = if self.service == Service::Claude {
            // 思考块在前，回复在文本块里。
            v["content"].as_array().map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<String>()
            })
        } else {
            v["choices"][0]["message"]["content"]
                .as_str()
                .map(str::to_string)
        }
        .ok_or_else(|| {
            AiError::InvalidOutput(
                mail_core::i18n::tr(
                    "接口返回中没有回复内容",
                    "The API response has no reply content",
                )
                .into(),
            )
        })?;
        extract_json(&content)
    }

    /// 模型拒绝回答，或输出太长被截断时，说明原因，而不是只说格式不对。
    fn check_stop(&self, reason: Option<&str>) -> Result<(), AiError> {
        let detail = match reason {
            Some("refusal" | "content_filter") => mail_core::i18n::tr(
                "服务商的安全检查拒绝了这次请求",
                "The provider's safety checks declined this request",
            ),
            Some("max_tokens" | "length") => mail_core::i18n::tr(
                "回复太长，被服务商截断",
                "The reply was too long and the provider cut it off",
            ),
            _ => return Ok(()),
        };
        Err(AiError::Http {
            tool: self.name.clone(),
            status: 200,
            detail: detail.into(),
        })
    }
}

fn http_error(tool: &str, status: u16, body: &str) -> AiError {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| error_message(&v))
        .unwrap_or_else(|| body.trim().chars().take(300).collect());
    let hint = match status {
        401 | 403 => mail_core::i18n::tr(
            "API 密钥无效或没有权限",
            "The API key is invalid or lacks permission",
        ),
        404 => mail_core::i18n::tr(
            "接口地址或模型名称不对",
            "The base URL or model name is wrong",
        ),
        429 => mail_core::i18n::tr(
            "请求太频繁或额度已用完",
            "Too many requests, or the quota is used up",
        ),
        _ => "",
    };
    let detail = match (hint.is_empty(), message.is_empty()) {
        (true, _) => message,
        (false, true) => hint.to_string(),
        (false, false) => format!("{hint}：{message}"),
    };
    AiError::Http {
        tool: tool.to_string(),
        status,
        detail,
    }
}

/// 结束原因：非流式响应、流式事件，两种接口的写法。
fn stop_reason(v: &Value) -> Option<&str> {
    v["choices"][0]["finish_reason"]
        .as_str()
        .or_else(|| v["stop_reason"].as_str())
        .or_else(|| v["delta"]["stop_reason"].as_str())
}

fn error_message(v: &Value) -> Option<String> {
    // Gemini 把错误放在数组里。
    let v = v.as_array().and_then(|a| a.first()).unwrap_or(v);
    let err = v.get("error").filter(|e| !e.is_null())?;
    err.get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| err.as_str().map(str::to_string))
}

/// 把 Server-Sent Events 中的增量拼成已生成的文本。
#[derive(Default)]
struct SseStream {
    generated: String,
    done: bool,
    stop: Option<String>,
    error: Option<String>,
}

impl SseStream {
    /// 输入一行；有新内容时返回 true。
    fn feed_line(&mut self, line: &str) -> bool {
        let Some(data) = line.trim_end_matches(['\r', '\n']).strip_prefix("data:") else {
            return false;
        };
        let data = data.trim();
        if data == "[DONE]" {
            self.done = true;
            return false;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return false;
        };
        if let Some(message) = error_message(&event) {
            self.error = Some(message);
            return false;
        }
        if let Some(reason) = stop_reason(&event) {
            self.stop = Some(reason.to_string());
        }
        if event["type"] == "message_stop" {
            self.done = true;
            return false;
        }
        // OpenAI 兼容接口在 choices 里，Claude 的 content_block_delta 直接带文本（思考内容不在 text 里）。
        let piece = event["choices"][0]["delta"]["content"]
            .as_str()
            .or_else(|| event["delta"]["text"].as_str());
        match piece {
            Some(piece) if !piece.is_empty() => {
                self.generated.push_str(piece);
                true
            }
            _ => false,
        }
    }
}

impl Backend for ApiBackend {
    fn name(&self) -> &str {
        &self.name
    }

    fn complete(&self, prompt: &Prompt) -> Result<Value, AiError> {
        let mut resp = self.send(prompt, false)?;
        let text = resp
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE)
            .read_to_string()
            .map_err(|e| self.network_error(e))?;
        self.parse_response(&text)
    }

    fn complete_streaming(
        &self,
        prompt: &Prompt,
        on_partial: &mut dyn FnMut(&str),
    ) -> Result<Value, AiError> {
        let mut resp = self.send(prompt, true)?;
        let is_sse = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("text/event-stream"));
        let mut reader = BufReader::new(resp.body_mut().with_config().limit(MAX_RESPONSE).reader());
        if !is_sse {
            // 服务忽略了 stream 参数，按普通响应处理。
            let mut text = String::new();
            std::io::Read::read_to_string(&mut reader, &mut text).map_err(AiError::Io)?;
            return self.parse_response(&text);
        }
        let mut stream = SseStream::default();
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    if stream.feed_line(&line) {
                        on_partial(&stream.generated);
                    }
                    if stream.done {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                    return Err(AiError::Timeout {
                        tool: self.name.clone(),
                        timeout: self.config.timeout,
                    });
                }
                Err(e) => {
                    return Err(AiError::Network {
                        tool: self.name.clone(),
                        detail: e.to_string(),
                    });
                }
            }
        }
        if let Some(message) = stream.error {
            return Err(AiError::Http {
                tool: self.name.clone(),
                status: 200,
                detail: message,
            });
        }
        self.check_stop(stream.stop.as_deref())?;
        extract_json(&stream.generated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    fn prompt() -> Prompt {
        Prompt {
            system: "SYSTEM".into(),
            user: "USER".into(),
            schema: json!({"type": "object"}),
        }
    }

    /// 本机的一次性 HTTP 服务：依次用给出的响应回答请求，并把收到的请求交给测试检查。
    fn serve(responses: Vec<String>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for response in responses {
                let (mut sock, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                // 读完请求头和 Content-Length 指定的正文。
                loop {
                    let n = sock.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if buf.len() >= end + 4 + len {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                tx.send(String::from_utf8_lossy(&buf).to_string()).unwrap();
                sock.write_all(response.as_bytes()).unwrap();
            }
        });
        (format!("http://{addr}/v1"), rx)
    }

    fn http(status: &str, content_type: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn backend(url: &str) -> ApiBackend {
        let mut config = ApiConfig::new(url, "test-model");
        config.api_key = Some("sk-test".into());
        ApiBackend::new(config).unwrap()
    }

    #[test]
    fn remote_plain_http_is_refused() {
        let err = ApiBackend::new(ApiConfig::new("http://api.example.com/v1", "m")).unwrap_err();
        assert!(matches!(err, AiError::Config(_)));
        assert!(ApiBackend::new(ApiConfig::new("http://localhost:11434/v1", "m")).is_ok());
        assert!(ApiBackend::new(ApiConfig::new("http://127.0.0.1:1234/v1", "m")).is_ok());
        assert!(ApiBackend::new(ApiConfig::new("ftp://example.com", "m")).is_err());
        assert!(ApiBackend::new(ApiConfig::new("https://api.example.com/v1", " ")).is_err());
    }

    #[test]
    fn endpoint_and_loopback() {
        let b = ApiBackend::new(ApiConfig::new(
            "https://api.deepseek.com/v1/",
            "deepseek-chat",
        ))
        .unwrap();
        assert_eq!(b.endpoint(), "https://api.deepseek.com/v1/chat/completions");
        assert_eq!(b.name(), "api.deepseek.com (deepseek-chat)");
        let full = ApiBackend::new(ApiConfig::new(
            "https://example.com/openai/chat/completions",
            "m",
        ))
        .unwrap();
        assert_eq!(
            full.endpoint(),
            "https://example.com/openai/chat/completions"
        );
        assert!(is_loopback("http://localhost:11434/v1"));
        assert!(is_loopback("http://[::1]:8080"));
        assert!(is_loopback("http://user@127.0.0.2/v1"));
        assert!(!is_loopback("https://localhost.example.com/v1"));
        assert!(!is_loopback("https://api.openai.com/v1"));
    }

    #[test]
    fn request_body_separates_rules_from_data() {
        let b = backend("https://api.example.com/v1");
        let body = b.request_body(&prompt(), false, true, None);
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], "SYSTEM");
        assert_eq!(body["messages"][1]["content"], "USER");
        assert_eq!(body["response_format"]["type"], "json_object");
        assert!(
            b.request_body(&prompt(), true, false, None)
                .get("response_format")
                .is_none()
        );
    }

    #[test]
    fn completes_with_bearer_key() {
        let reply = json!({"choices": [{"message": {"content": "```json\n{\"x\": 1}\n```"}}]});
        let (url, requests) = serve(vec![http("200 OK", "application/json", &reply.to_string())]);
        let value = backend(&url).complete(&prompt()).unwrap();
        assert_eq!(value, json!({"x": 1}));
        let request = requests.recv().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions "));
        assert!(request.contains("Bearer sk-test"));
        assert!(request.contains("\"USER\""));
    }

    #[test]
    fn retries_without_response_format_on_400() {
        let bad = json!({"error": {"message": "response_format is not supported"}});
        let ok = json!({"choices": [{"message": {"content": "{\"x\": 2}"}}]});
        let (url, requests) = serve(vec![
            http("400 Bad Request", "application/json", &bad.to_string()),
            http("200 OK", "application/json", &ok.to_string()),
        ]);
        assert_eq!(backend(&url).complete(&prompt()).unwrap(), json!({"x": 2}));
        assert!(requests.recv().unwrap().contains("response_format"));
        assert!(!requests.recv().unwrap().contains("response_format"));
    }

    #[test]
    fn reports_bad_key() {
        let bad = json!({"error": {"message": "Incorrect API key provided"}});
        let (url, _requests) = serve(vec![http(
            "401 Unauthorized",
            "application/json",
            &bad.to_string(),
        )]);
        let err = backend(&url).complete(&prompt()).unwrap_err();
        match err {
            AiError::Http { status, detail, .. } => {
                assert_eq!(status, 401);
                assert!(detail.contains("API key is invalid"));
                assert!(detail.contains("Incorrect API key"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn streams_server_sent_events() {
        let events = [
            json!({"choices": [{"delta": {"role": "assistant"}}]}),
            json!({"choices": [{"delta": {"content": "{\"body\": \"Hi Ma"}}]}),
            json!({"choices": [{"delta": {"content": "ya\"}"}}]}),
        ];
        let mut body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        body.push_str("data: [DONE]\n\n");
        let (url, requests) = serve(vec![http("200 OK", "text/event-stream", &body)]);
        let mut seen = Vec::new();
        let value = backend(&url)
            .complete_streaming(&prompt(), &mut |s| seen.push(s.to_string()))
            .unwrap();
        assert_eq!(value, json!({"body": "Hi Maya"}));
        assert_eq!(
            crate::partial_string_field(&seen[0], "body").as_deref(),
            Some("Hi Ma")
        );
        let request = requests.recv().unwrap();
        let (_, sent) = request.split_once("\r\n\r\n").unwrap();
        let sent: Value = serde_json::from_str(sent).unwrap();
        assert_eq!(sent["stream"], true);
    }

    fn body_with(url: &str, model: &str, effort: Effort) -> Value {
        let b = ApiBackend::new(ApiConfig::new(url, model)).unwrap();
        b.request_body(&prompt(), false, true, Some(effort))
    }

    #[test]
    fn effort_is_written_the_way_each_service_expects() {
        let openai = body_with("https://api.openai.com/v1", "gpt-6-luna", Effort::Off);
        assert_eq!(openai["reasoning_effort"], "none");
        let gemini = body_with(
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "gemini-helium",
            Effort::Low,
        );
        assert_eq!(gemini["reasoning_effort"], "low");
        let deepseek = body_with("https://api.deepseek.com", "deepseek-flash", Effort::Off);
        assert_eq!(deepseek["thinking"]["type"], "disabled");
        let qwen = body_with(
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen3.8-flash",
            Effort::Off,
        );
        assert_eq!(qwen["enable_thinking"], false);
        let router = body_with(
            "https://openrouter.ai/api/v1",
            "openai/gpt-6-luna",
            Effort::Low,
        );
        assert_eq!(router["reasoning"]["effort"], "low");
        // 不认识的服务不发送多余的参数；仿冒的主机名不算。
        assert!(efforts("https://api.example.com/v1", "m").is_empty());
        assert!(efforts("https://notopenai.com/v1", "gpt-6-luna").is_empty());
        assert!(efforts("http://localhost:11434/v1", "qwen3").is_empty());
    }

    #[test]
    fn suggested_effort_prefers_low() {
        let of = |url, model| suggested_effort(&efforts(url, model));
        assert_eq!(
            of("https://api.anthropic.com/v1", "claude-haiku-5-5"),
            Some(Effort::Low)
        );
        assert_eq!(
            of("https://dashscope.aliyuncs.com/compatible-mode/v1", "q"),
            Some(Effort::Off)
        );
        assert_eq!(of("http://localhost:1234/v1", "m"), None);
    }

    #[test]
    fn claude_uses_the_messages_api() {
        let mut config = ApiConfig::new("https://api.anthropic.com/v1/", "claude-haiku-5-5");
        config.api_key = Some("sk-ant".into());
        let b = ApiBackend::new(config).unwrap();
        assert_eq!(b.endpoint(), "https://api.anthropic.com/v1/messages");
        let body = b.request_body(&prompt(), true, true, Some(Effort::Low));
        assert_eq!(body["system"], "SYSTEM");
        assert_eq!(body["messages"][0]["content"], "USER");
        assert_eq!(body["output_config"]["effort"], "low");
        assert!(body.get("response_format").is_none());
        assert!(body["max_tokens"].as_u64().unwrap() > 0);
        let headers = auth_headers(b.service, Some("sk-ant"));
        assert!(headers.contains(&("x-api-key", "sk-ant".into())));
        assert!(!headers.iter().any(|(n, _)| *n == "Authorization"));

        let reply = json!({
            "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": "{\"x\": 1}"}],
            "stop_reason": "end_turn",
        });
        assert_eq!(
            b.parse_response(&reply.to_string()).unwrap(),
            json!({"x": 1})
        );
        let refused = json!({"content": [], "stop_reason": "refusal"});
        let err = b.parse_response(&refused.to_string()).unwrap_err();
        assert!(matches!(err, AiError::Http { .. }), "{err:?}");
    }

    #[test]
    fn reads_claude_stream_events() {
        let mut s = SseStream::default();
        for event in [
            json!({"type": "message_start", "message": {"stop_reason": null}}),
            json!({"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": "hmm"}}),
            json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "{\"x\""}}),
            json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": ": 1}"}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}}),
            json!({"type": "message_stop"}),
        ] {
            s.feed_line("event: x");
            s.feed_line(&format!("data: {event}"));
        }
        assert_eq!(s.generated, "{\"x\": 1}");
        assert_eq!(s.stop.as_deref(), Some("end_turn"));
        assert!(s.done);
    }

    #[test]
    fn retries_without_an_unsupported_effort() {
        let bad = json!([{"error": {"message": "Thinking level is not supported"}}]);
        let ok = json!({"choices": [{"message": {"content": "{\"x\": 3}"}}]});
        let (url, requests) = serve(vec![
            http("400 Bad Request", "application/json", &bad.to_string()),
            http("200 OK", "application/json", &ok.to_string()),
        ]);
        let mut b = backend(&url);
        b.service = Service::Gemini;
        b.config.effort = Some(Effort::Low);
        assert_eq!(b.complete(&prompt()).unwrap(), json!({"x": 3}));
        assert!(requests.recv().unwrap().contains("reasoning_effort"));
        let second = requests.recv().unwrap();
        assert!(!second.contains("reasoning_effort"));
        assert!(second.contains("response_format"));
    }

    #[test]
    fn lists_text_models() {
        let list = json!({"data": [
            {"id": "models/gemini-helium"}, {"id": "gemini-embedding-2"}, {"id": "a-model"},
        ]});
        let (url, requests) = serve(vec![
            http("200 OK", "application/json", &list.to_string()),
            http(
                "401 Unauthorized",
                "application/json",
                r#"{"error":{"message":"bad key"}}"#,
            ),
        ]);
        let ids: Vec<String> = list_models(&url, Some("sk-test"))
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, ["a-model", "gemini-helium"]);
        let request = requests.recv().unwrap();
        assert!(request.starts_with("GET /v1/models "));
        assert!(request.contains("Bearer sk-test"));
        let err = list_models(&url, Some("x")).unwrap_err();
        assert!(matches!(err, AiError::Http { status: 401, .. }));
        assert!(list_models("http://api.example.com/v1", Some("x")).is_err());

        let router = json!({"data": [
            {"id": "z/fast", "reasoning": {"supported_efforts": ["max", "low", "none"]}},
            {"id": "z/plain"}, {"id": "z/fast:batch"},
        ]});
        let models = parse_models(&router, "https://openrouter.ai/api/v1");
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].efforts, [Effort::Off, Effort::Low]);
        assert!(models[1].efforts.is_empty());
    }
}
