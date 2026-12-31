//! “设置 › AI 设置”中更换一个连接的模型和思考强度，选好立即保存。
//!
//! 展开时才读取可用模型（`agy models`、`ollama list` 或 API 的模型列表），
//! 打开设置窗口本身不运行任何命令，也不联网。

use crate::ai_settings::{AiConnection, ConnKind, background};
use crate::lang::tr;
use ai::cli::{AgyModel, Effort, split_agy_model};
use dioxus::prelude::*;

/// 下拉框中“其他（手动填写）”一项的值。
const CUSTOM: &str = "__custom__";

/// Claude Code 的模型别名，总是指向各系列的最新模型。
const CLAUDE_MODELS: &[(&str, &str)] = &[
    ("fable", "Fable"),
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

/// 这种连接能否在界面中更换模型。Codex 只能用命令行参数临时启用。
pub fn can_change(kind: ConnKind) -> bool {
    kind != ConnKind::Codex
}

/// 这种连接能否设置思考强度。
pub fn has_effort(conn: &AiConnection) -> bool {
    !default_efforts(conn, conn.model.as_deref().unwrap_or_default()).is_empty()
}

/// 连接卡片上的写法。
pub fn effort_short(effort: Effort) -> &'static str {
    match effort {
        Effort::Off => tr("关闭", "off"),
        Effort::Low => tr("低", "low"),
        Effort::Medium => tr("中", "medium"),
        Effort::High => tr("高", "high"),
        Effort::XHigh => tr("很高", "very high"),
        Effort::Max => tr("最高", "maximum"),
    }
}

/// 下拉框中的写法。
pub fn effort_name(effort: Effort) -> &'static str {
    match effort {
        Effort::Off => tr("关闭（最快）", "Off (fastest)"),
        Effort::Low => tr("低（较快）", "Low (faster)"),
        Effort::Medium => tr("中", "Medium"),
        Effort::High => tr("高", "High"),
        Effort::XHigh => tr("很高", "Very high"),
        Effort::Max => tr("最高（最慢）", "Maximum (slowest)"),
    }
}

/// 一个可选的模型和它支持的思考强度。
#[derive(Debug, Clone, PartialEq)]
struct ModelOption {
    id: String,
    name: String,
    efforts: Vec<Effort>,
}

impl From<AgyModel> for ModelOption {
    fn from(m: AgyModel) -> Self {
        Self {
            id: m.id,
            name: m.name,
            efforts: m.efforts,
        }
    }
}

/// 不需要运行命令就知道的模型。
fn known_models(kind: ConnKind) -> Vec<ModelOption> {
    match kind {
        ConnKind::Claude => CLAUDE_MODELS
            .iter()
            .map(|(id, name)| ModelOption {
                id: (*id).into(),
                name: (*name).into(),
                efforts: Effort::ALL.to_vec(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 不在列表里的模型（或工具的默认模型）可以选的思考强度。API 接口按服务商和模型名判断。
fn default_efforts(conn: &AiConnection, model: &str) -> Vec<Effort> {
    match conn.kind {
        ConnKind::Api => ai::api::efforts(conn.base_url.as_deref().unwrap_or_default(), model),
        ConnKind::Claude => Effort::ALL.to_vec(),
        ConnKind::Antigravity => vec![Effort::Low, Effort::Medium, Effort::High],
        _ => Vec::new(),
    }
}

/// 连接当前的模型（为空表示工具的默认模型）和思考强度。
/// 手动填写的 agy 模型名可以自带思考强度，例如 `gemini-4-carbon-low`。
fn selection(conn: &AiConnection) -> (String, Option<Effort>) {
    let model = conn.model.as_deref().unwrap_or_default().trim();
    if conn.kind == ConnKind::Antigravity {
        let (id, embedded) = split_agy_model(model);
        (id, conn.effort.or(embedded))
    } else {
        (model.to_string(), conn.effort)
    }
}

/// 换成 `model`（为空表示默认模型），新模型不支持原来的思考强度时改回默认强度。
fn with_model(conn: &AiConnection, model: &str, efforts: &[Effort]) -> AiConnection {
    let mut next = conn.clone();
    let model = model.trim();
    next.model = (!model.is_empty()).then(|| model.to_string());
    next.effort = selection(conn).1.filter(|e| efforts.contains(e));
    next
}

fn with_effort(conn: &AiConnection, effort: Option<Effort>) -> AiConnection {
    let mut next = conn.clone();
    let model = selection(conn).0;
    next.model = (!model.is_empty()).then_some(model);
    next.effort = effort;
    next
}

fn load_models(conn: &AiConnection) -> Result<Vec<ModelOption>, String> {
    let program = conn.program.as_deref();
    match conn.kind {
        ConnKind::Antigravity => ai::cli::agy_models(program)
            .map(|list| list.into_iter().map(Into::into).collect())
            .map_err(|e| e.to_string()),
        ConnKind::Ollama => ai::cli::ollama_models(program)
            .map(|list| {
                list.into_iter()
                    .map(|m| ModelOption {
                        name: m.clone(),
                        id: m,
                        efforts: Vec::new(),
                    })
                    .collect()
            })
            .map_err(|e| e.to_string()),
        ConnKind::Api => conn
            .api_models()
            .map(|list| {
                list.into_iter()
                    .map(|m| ModelOption {
                        name: m.id.clone(),
                        id: m.id,
                        efforts: m.efforts,
                    })
                    .collect()
            })
            .map_err(|e| e.to_string()),
        _ => Ok(known_models(conn.kind)),
    }
}

/// 下拉框：原生界面用 [`crate::platform::NativeSelect`]，网页界面用 `select`。
#[component]
pub fn Picker(
    label: &'static str,
    options: Vec<(String, String)>,
    selected: String,
    disabled: bool,
    on_select: EventHandler<String>,
) -> Element {
    if crate::platform::WEBVIEW {
        return rsx! {
            select { aria_label: label, disabled, onchange: move |e| on_select.call(e.value()),
                for (value, title) in options {
                    option { key: "{value}", value: "{value}", selected: value == selected, "{title}" }
                }
            }
        };
    }
    rsx! {
        crate::platform::NativeSelect { label, options, selected, disabled, on_select: move |v| on_select.call(v) }
    }
}

#[component]
pub fn ModelSettings(
    conn: AiConnection,
    disabled: bool,
    /// 选好后的连接，由设置面板保存。
    on_change: EventHandler<AiConnection>,
) -> Element {
    let is_api = conn.kind == ConnKind::Api;
    let needs_loading = is_api || matches!(conn.kind, ConnKind::Antigravity | ConnKind::Ollama);
    let mut loaded = use_signal({
        let kind = conn.kind;
        move || (!needs_loading).then(|| Ok::<_, String>(known_models(kind)))
    });
    let mut custom = use_signal(|| false);
    let mut typed = use_signal({
        let model = conn.model.clone().unwrap_or_default();
        move || model
    });
    use_hook({
        let conn = conn.clone();
        move || {
            if needs_loading {
                spawn(async move {
                    let result =
                        background(move || load_models(&conn))
                            .await
                            .unwrap_or_else(|| {
                                Err(tr(
                                    "后台任务意外结束",
                                    "The background task stopped unexpectedly",
                                )
                                .into())
                            });
                    loaded.set(Some(result));
                });
            }
        }
    });

    let (model, effort) = selection(&conn);
    let models = match &*loaded.read() {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };
    let loading = loaded.read().is_none();
    let listed = models.iter().find(|m| m.id == model).cloned();
    // 没有可选的列表（读取失败）时直接填写。
    let manual = !loading && (custom() || models.is_empty());
    let has_default = matches!(conn.kind, ConnKind::Claude | ConnKind::Antigravity);

    let mut options: Vec<(String, String)> = Vec::new();
    if has_default {
        options.push((String::new(), tr("默认", "Default").into()));
    }
    options.extend(models.iter().map(|m| (m.id.clone(), m.name.clone())));
    if !model.is_empty() && listed.is_none() {
        options.push((model.clone(), model.clone()));
    }
    if !loading {
        options.push((
            CUSTOM.into(),
            tr("其他（手动填写）", "Other (enter a name)").into(),
        ));
    }

    let mut efforts = match &listed {
        Some(m) => m.efforts.clone(),
        None if model.is_empty() || is_api => default_efforts(&conn, &model),
        None => Vec::new(),
    };
    // 已保存的强度总要显示出来，才能看到并改掉。
    if let Some(e) = effort
        && !efforts.contains(&e)
    {
        efforts.push(e);
    }
    // 只能关闭思考的模型也要给出选择；其他只有一种强度的没什么可选。
    let pick_efforts = (!manual || is_api) && (efforts.len() > 1 || efforts.contains(&Effort::Off));
    let effort_options: Vec<(String, String)> =
        std::iter::once((String::new(), tr("默认", "Default").to_string()))
            .chain(
                efforts
                    .iter()
                    .map(|e| (e.as_str().to_string(), effort_name(*e).to_string())),
            )
            .collect();

    let pick_model = {
        let conn = conn.clone();
        let models = models.clone();
        move |value: String| {
            if value == CUSTOM {
                custom.set(true);
                return;
            }
            custom.set(false);
            let efforts = match models.iter().find(|m| m.id == value) {
                Some(m) => m.efforts.clone(),
                None => default_efforts(&conn, &value),
            };
            typed.set(value.clone());
            on_change.call(with_model(&conn, &value, &efforts));
        }
    };
    let pick_effort = {
        let conn = conn.clone();
        move |value: String| on_change.call(with_effort(&conn, Effort::parse(&value)))
    };
    let save_typed = {
        let conn = conn.clone();
        move |e: FormEvent| {
            e.prevent_default();
            let name = typed.peek().trim().to_string();
            if name.is_empty() && !has_default {
                return;
            }
            custom.set(false);
            // 手动填写的命令行模型不知道支持哪些思考强度，不沿用原来的。
            let efforts = if is_api {
                default_efforts(&conn, &name)
            } else {
                Vec::new()
            };
            on_change.call(with_model(&conn, &name, &efforts));
        }
    };

    rsx! {
        div { class: "model-settings",
            if !manual || custom() {
                div { class: "model-field",
                    div { class: "field-label", {tr("模型", "Model")} }
                    Picker { label: tr("模型", "Model"), options, disabled: disabled || loading,
                        selected: if custom() { CUSTOM.to_string() } else { model.clone() },
                        on_select: pick_model }
                }
            }
            if pick_efforts {
                div { class: "model-field",
                    div { class: "field-label", {tr("思考强度", "Thinking effort")} }
                    Picker { label: tr("思考强度", "Thinking effort"), options: effort_options, disabled,
                        selected: effort.map(|e| e.as_str().to_string()).unwrap_or_default(),
                        on_select: pick_effort }
                }
            }
            if manual {
                form { class: "model-custom", onsubmit: save_typed,
                    input { aria_label: tr("模型名称", "Model name"), placeholder: tr("模型名称", "Model name"),
                        value: "{typed}", spellcheck: false, disabled,
                        oninput: move |e| typed.set(e.value()) }
                    button { class: "ghost small", r#type: "submit", disabled, {tr("保存", "Save")} }
                }
            }
            if loading {
                p { class: "ai-note", {tr("正在读取可用的模型…", "Reading the available models…")} }
            } else if let Some(Err(e)) = &*loaded.read() {
                p { class: "ai-note", {t!("无法读取模型列表，可以手动填写：{e}", "Cannot read the model list; enter a name instead: {e}")} }
            }
            if pick_efforts && !loading {
                p { class: "ai-note", {tr(
                    "思考强度越低越快，越高越细致。修改后对下一次使用生效。",
                    "Lower effort is faster; higher effort is more thorough. A change applies from the next use.",
                )} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_model_keeps_only_supported_effort() {
        let mut conn = AiConnection::cli(ConnKind::Antigravity);
        conn.model = Some("gemini-4-neon".into());
        conn.effort = Some(Effort::XHigh);
        let next = with_model(&conn, "gemini-4-carbon", &[Effort::Low, Effort::High]);
        assert_eq!(next.model.as_deref(), Some("gemini-4-carbon"));
        assert_eq!(next.effort, None);
        conn.effort = Some(Effort::Low);
        let next = with_model(&conn, "gemini-4-carbon", &[Effort::Low, Effort::High]);
        assert_eq!(next.effort, Some(Effort::Low));
        assert_eq!(with_model(&conn, " ", &[]).model, None);
    }

    #[test]
    fn effort_in_a_typed_agy_name_is_shown_and_replaced() {
        let mut conn = AiConnection::cli(ConnKind::Antigravity);
        conn.model = Some("gemini-4-carbon-low".into());
        assert_eq!(
            selection(&conn),
            ("gemini-4-carbon".into(), Some(Effort::Low))
        );
        let next = with_effort(&conn, None);
        assert_eq!(next.model.as_deref(), Some("gemini-4-carbon"));
        assert_eq!(next.effort, None);
        // 其他服务的模型名不拆。
        let mut claude = AiConnection::cli(ConnKind::Claude);
        claude.model = Some("model-low".into());
        assert_eq!(selection(&claude), ("model-low".into(), None));
    }
}
