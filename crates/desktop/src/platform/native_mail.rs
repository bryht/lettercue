//! 每封来信的 HTML 在独立的 Blitz 文档内排版。

use blitz_dom::{
    Attribute, DocGuard, DocGuardMut, Document, DocumentConfig, LocalName, NodeId, QualName, ns,
};
use blitz_html::HtmlDocument;
use blitz_traits::events::{MouseEventButton, UiEvent};
use blitz_traits::navigation::{NavigationOptions, NavigationProvider};
use blitz_traits::net::{AbortController, Bytes, Method, NetHandler, NetProvider, Request, Url};
use blitz_traits::shell::ColorScheme;
use dioxus::prelude::*;
use dioxus_native::SubDocumentAttr;
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::task::Context;
use std::time::Duration;

#[derive(Default)]
struct MailResources {
    /// 标签中直接引用的图片才会获发临时地址。CSS 外链、样式表和字体不能借此联网。
    remote: RwLock<HashMap<String, Url>>,
    /// 下载失败的图片的临时地址：正文随后把其中带说明文字的图片换成文字（见 `MailDocument::poll`）。
    failed: Arc<Mutex<Vec<String>>>,
}

impl NetProvider for MailResources {
    fn fetch(&self, _doc_id: usize, request: Request, handler: Box<dyn NetHandler>) {
        let url = String::from(request.url);
        if request.method != Method::GET {
            return handler.error(url, "Blocked email resource method".into());
        }
        if let Some(bytes) = inline_resource(&url) {
            return handler.bytes(url, bytes);
        }
        let Some(remote) = self.remote.read().unwrap().get(&url).cloned() else {
            return handler.error(url, "Blocked email resource".into());
        };
        let signal = request.signal;
        let failed = self.failed.clone();
        tokio::spawn(async move {
            static REQUESTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
            let _slot = REQUESTS.acquire().await.expect("image scheduler is open");
            let aborted = || signal.as_ref().is_some_and(|s| s.aborted());
            if aborted() {
                return handler.error(url, "Cancelled email image".into());
            }
            let result = tokio::task::spawn_blocking(move || download_image(&remote)).await;
            match result {
                Ok(Ok(bytes)) if !aborted() => handler.bytes(url, bytes),
                _ if aborted() => handler.error(url, "Cancelled email image".into()),
                _ => {
                    failed.lock().unwrap().push(url.clone());
                    handler.error(url, "Could not load email image".into())
                }
            }
        });
    }
}

fn download_image(url: &Url) -> Result<Bytes, String> {
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(12)))
            .build()
            .into()
    });
    let mut response = AGENT
        .get(url.as_str())
        .header("Accept", "image/*")
        .call()
        .map_err(|e| e.to_string())?;
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or_default()
        .trim();
    if !mail_core::inline::is_inline_image_type(content_type) {
        return Err("Unsupported email image type".into());
    }
    response
        .body_mut()
        .with_config()
        .limit(12 * 1024 * 1024)
        .read_to_vec()
        .map(Bytes::from)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_height_adds_the_overflow() {
        // 正文比 body 高时，总高度是 body 的高度加上超出的部分。
        assert_eq!(content_height(440.0, 960.5), 1401);
        assert_eq!(content_height(300.0, 0.0), 300);
        // 很短的正文不低于一行字的高度。
        assert_eq!(content_height(10.0, 0.0), MIN_HEIGHT);
    }

    /// 用与阅读框相同的 `MailDocument` 按给定深浅色排版来信，像界面里一样先浅色、再由外层切换。
    fn mail_in(body_html: &str, scheme: ColorScheme) -> MailDocument {
        let srcdoc = crate::mail_html::email_srcdoc(body_html, false, None);
        let (events, _) = futures_channel::mpsc::unbounded();
        let mut doc = MailDocument::new(&srcdoc, false, events);
        set_scheme(&mut doc, scheme);
        doc
    }

    fn set_scheme(doc: &mut MailDocument, scheme: ColorScheme) {
        doc.html.viewport_mut().color_scheme = scheme;
        doc.html.resolve(0.0);
        doc.poll(None);
        doc.html.resolve(0.0);
    }

    fn style(doc: &MailDocument, selector: &str, property: &str) -> String {
        let node = doc.html.query_selector(selector).unwrap().unwrap();
        doc.html.resolved_style_value(node, property)
    }

    /// 在 `(x, y)` 连按 `clicks` 次，最后一次按住拖到 `drag`（如果有）再放开，返回选中的文字。
    fn click(
        doc: &mut MailDocument,
        x: f32,
        y: f32,
        clicks: u32,
        drag: Option<(f32, f32)>,
    ) -> String {
        use blitz_traits::events::{
            BlitzPointerEvent, BlitzPointerId, MouseEventButtons, PointerCoords, PointerDetails,
        };
        let pointer = |x, y, buttons| BlitzPointerEvent {
            id: BlitzPointerId::mouse(),
            is_primary: true,
            coords: PointerCoords {
                page_x: x,
                page_y: y,
                screen_x: x,
                screen_y: y,
                client_x: x,
                client_y: y,
            },
            button: MouseEventButton::Main,
            buttons,
            mods: Default::default(),
            details: PointerDetails::default(),
            element: Default::default(),
            active_pointers: Default::default(),
        };
        let (up, down) = (MouseEventButtons::None, MouseEventButtons::Primary);
        doc.handle_ui_event(UiEvent::PointerMove(pointer(x, y, up)));
        for i in 1..=clicks {
            doc.handle_ui_event(UiEvent::PointerDown(pointer(x, y, down)));
            let (mut x, mut y) = (x, y);
            if let Some(to) = drag.filter(|_| i == clicks) {
                (x, y) = to;
                doc.handle_ui_event(UiEvent::PointerMove(pointer(x, y, down)));
            }
            doc.handle_ui_event(UiEvent::PointerUp(pointer(x, y, up)));
        }
        doc.html.get_selected_text().unwrap_or_default()
    }

    /// 每行 20px，字宽由字体决定：点在行首几个像素处，一定落在第一个字上。
    const LINES: &str = r#"<div style="font-size:16px;line-height:20px;margin:-16px;width:300px">quarterly numbers, attached<br>second line<br><br>third 会议纪要</div><p style="line-height:20px;margin:16px -16px">another block</p>"#;

    #[test]
    fn repeated_clicks_select_word_line_and_paragraph() {
        let select = |y: f32, clicks| {
            let mut doc = mail_in(LINES, ColorScheme::Light);
            click(&mut doc, 4.0, y, clicks, None)
        };
        assert_eq!(select(10.0, 1), "");
        assert_eq!(select(10.0, 2), "quarterly");
        assert_eq!(select(10.0, 3), "quarterly numbers, attached");
        assert_eq!(select(10.0, 4), "quarterly numbers, attached\nsecond line");
        assert_eq!(select(10.0, 5), "quarterly numbers, attached\nsecond line");
        assert_eq!(select(30.0, 3), "second line");
        assert_eq!(select(70.0, 4), "third 会议纪要");
        // 空行上没有可选的文字。
        assert_eq!(select(50.0, 2), "");
        assert_eq!(select(50.0, 4), "");
    }

    #[test]
    fn line_selection_follows_soft_wraps() {
        let wrapped = LINES.replace("width:300px", "width:90px");
        let mut doc = mail_in(&wrapped, ColorScheme::Light);
        let line = click(&mut doc, 4.0, 10.0, 3, None);
        assert_eq!(line, "quarterly");
        let mut doc = mail_in(&wrapped, ColorScheme::Light);
        let paragraph = click(&mut doc, 4.0, 10.0, 4, None);
        assert_eq!(paragraph, "quarterly numbers, attached\nsecond line");
    }

    #[test]
    fn dragging_after_a_double_click_extends_by_words() {
        let mut doc = mail_in(LINES, ColorScheme::Light);
        // 手抖几个像素不会丢掉已选中的词。
        assert_eq!(
            click(&mut doc, 4.0, 10.0, 2, Some((9.0, 12.0))),
            "quarterly"
        );
        let mut doc = mail_in(LINES, ColorScheme::Light);
        assert_eq!(
            click(&mut doc, 4.0, 10.0, 2, Some((4.0, 30.0))),
            "quarterly numbers, attached\nsecond"
        );
        let mut doc = mail_in(LINES, ColorScheme::Light);
        assert_eq!(
            click(&mut doc, 4.0, 30.0, 2, Some((4.0, 10.0))),
            "quarterly numbers, attached\nsecond"
        );
    }

    const PLAIN: &str = "<p>Hello</p>";
    const DESIGNED: &str =
        r##"<table bgcolor="#ffffff"><tr><td style="color:#333333">Hi</td></tr></table>"##;
    /// 像 LinkedIn 的提醒邮件：写了一点深色样式，但正文仍是白底黑字。
    const PARTLY_DARK: &str = r##"<style>@media (prefers-color-scheme: dark){.logo{display:none}}</style><table bgcolor="#ffffff"><tr><td style="color:#000000">Hi <a href="https://e.test" style="color:#0a66c2">jobs</a></td></tr></table>"##;

    #[test]
    fn plain_mail_body_follows_light_and_dark_theme() {
        // 没有自带颜色的来信直接用应用的配色：浅色时深色字，深色时浅色字，背景都透明。
        let doc = mail_in(PLAIN, ColorScheme::Light);
        assert_eq!(style(&doc, "body", "color"), "rgb(31, 35, 40)");
        assert_eq!(style(&doc, "body", "background-color"), "rgba(0, 0, 0, 0)");

        let doc = mail_in(PLAIN, ColorScheme::Dark);
        assert_eq!(style(&doc, "body", "color"), "rgb(229, 232, 230)");
        assert_eq!(style(&doc, "body", "background-color"), "rgba(0, 0, 0, 0)");
        assert_eq!(style(&doc, "p", "color"), "rgb(229, 232, 230)");
    }

    #[test]
    fn designed_mail_body_turns_dark_without_filters() {
        // 自带颜色的来信：浅色时原样显示在白底上。
        let mut doc = mail_in(DESIGNED, ColorScheme::Light);
        assert_eq!(
            style(&doc, "html", "background-color"),
            "rgb(255, 255, 255)"
        );
        assert_eq!(
            style(&doc, "table", "background-color"),
            "rgb(255, 255, 255)"
        );
        assert_eq!(style(&doc, "td", "color"), "rgb(51, 51, 51)");

        // 深色时颜色直接改写（原生渲染器不绘制 CSS filter）：白底变深，深色字变浅。
        set_scheme(&mut doc, ColorScheme::Dark);
        assert_eq!(style(&doc, "body", "filter"), "none");
        assert_eq!(style(&doc, "html", "background-color"), "rgb(26, 26, 26)");
        assert_eq!(style(&doc, "body", "background-color"), "rgb(26, 26, 26)");
        assert_eq!(style(&doc, "table", "background-color"), "rgb(26, 26, 26)");
        assert_eq!(style(&doc, "td", "color"), "rgb(189, 189, 189)");

        // 切回浅色时恢复原样。
        set_scheme(&mut doc, ColorScheme::Light);
        assert_eq!(
            style(&doc, "table", "background-color"),
            "rgb(255, 255, 255)"
        );
        assert_eq!(style(&doc, "td", "color"), "rgb(51, 51, 51)");
        assert_eq!(
            style(&doc, "html", "background-color"),
            "rgb(255, 255, 255)"
        );
    }

    #[test]
    fn partly_dark_mail_still_gets_a_dark_body() {
        let doc = mail_in(PARTLY_DARK, ColorScheme::Dark);
        assert_eq!(style(&doc, "table", "background-color"), "rgb(26, 26, 26)");
        assert_eq!(style(&doc, "td", "color"), "rgb(230, 230, 230)");
        // 链接仍是蓝色，只是调亮。
        let link = style(&doc, "a", "color");
        let [r, g, b, _] = parse_rgba(&link).unwrap();
        assert!(b > r && b > g && lightness([r, g, b]) > 0.5, "{link}");
    }

    #[test]
    fn dark_colors_only_fix_what_would_be_unreadable() {
        // 已经是深色的背景和浅色的字保持不变。
        assert_eq!(
            dark_background(parse_rgba("rgb(20, 20, 20)").unwrap()),
            None
        );
        assert_eq!(
            dark_foreground(parse_rgba("rgb(240, 240, 240)").unwrap()),
            None
        );
        assert_eq!(
            dark_background(parse_rgba("rgba(0, 0, 0, 0)").unwrap()),
            None
        );
        assert_eq!(
            dark_background(parse_rgba("rgba(255, 255, 255, 0.5)").unwrap()).as_deref(),
            Some("rgba(26, 26, 26, 0.5)")
        );
    }

    #[test]
    fn serves_inline_images_and_fonts_only() {
        assert_eq!(
            inline_resource("data:image/png;base64,aW1hZ2U=").unwrap(),
            Bytes::from_static(b"image")
        );
        assert!(inline_resource("data:font/woff2,embedded").is_some());
        assert!(inline_resource("data:text/css,body{}").is_none());
        assert!(inline_resource("https://example.test/image.png").is_none());
        assert!(inline_resource("file:///example.png").is_none());
    }
}

pub(super) fn inline_resource(url: &str) -> Option<Bytes> {
    let data = data_url::DataUrl::process(url).ok()?;
    if !matches!(data.mime_type().type_.as_str(), "image" | "font") {
        return None;
    }
    let (bytes, _) = data.decode_to_vec().ok()?;
    Some(bytes.into())
}

struct MailNavigation;

impl NavigationProvider for MailNavigation {
    fn navigate_to(&self, options: NavigationOptions) {
        if options.method == Method::GET {
            crate::links::route(options.url.as_str());
        }
    }
}

enum ReaderEvent {
    Height(u32),
    Selected,
}

struct MailDocument {
    html: HtmlDocument,
    resources: Arc<MailResources>,
    abort: Option<AbortController>,
    body: Option<NodeId>,
    last_height: Option<u32>,
    pending_remote: bool,
    events: UnboundedSender<ReaderEvent>,
    /// 深色时改写过颜色的元素和它们原来的 `style`；`None` 表示正文按浅色显示。
    dark_styles: Option<Vec<(NodeId, Option<String>)>>,
}

impl MailDocument {
    fn new(srcdoc: &str, allow_remote: bool, events: UnboundedSender<ReaderEvent>) -> Self {
        let resources = Arc::new(MailResources::default());
        let abort = AbortController::default();
        let html = HtmlDocument::from_html(
            srcdoc,
            DocumentConfig {
                base_url: Some("about:blank".into()),
                net_provider: Some(resources.clone()),
                navigation_provider: Some(Arc::new(MailNavigation)),
                abort_signal: Some(abort.signal.clone()),
                ..Default::default()
            },
        );
        let mut document = Self {
            body: html.query_selector("body").ok().flatten(),
            html,
            resources,
            abort: Some(abort),
            last_height: None,
            pending_remote: allow_remote,
            events,
            dark_styles: None,
        };
        if !allow_remote {
            document.show_blocked_image_alts();
        }
        document
    }

    /// 不加载外部图片时，带说明文字（alt）的外部图片换成这段文字，和浏览器显示不出图片时一样，
    /// 正文里的图片按钮、标志等不会变成空白。
    fn show_blocked_image_alts(&mut self) {
        self.show_image_alts(|src| {
            Url::parse(src).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
        });
    }

    /// 把 `src` 满足 `matches` 且带说明文字的图片换成说明文字。
    fn show_image_alts(&mut self, matches: impl Fn(&str) -> bool) {
        let (source, alt) = (LocalName::from("src"), LocalName::from("alt"));
        let images = self
            .html
            .query_selector_all("img[src][alt]")
            .unwrap_or_default();
        let blocked = images
            .iter()
            .filter_map(|&node| {
                let element = self.html.get_node(node)?.element_data()?;
                let text = element.attr(alt.clone())?.trim();
                (matches(element.attr(source.clone())?) && !text.is_empty())
                    .then(|| (node, text.to_owned()))
            })
            .collect::<Vec<_>>();
        if blocked.is_empty() {
            return;
        }
        let mut document = self.html.mutate();
        for (node, text) in blocked {
            let class = Attribute {
                name: QualName::new(None, ns!(), LocalName::from("class")),
                value: "lettercue-image-alt".into(),
            };
            let span = document.create_element(
                QualName::new(None, ns!(html), LocalName::from("span")),
                vec![class],
            );
            let text = document.create_text_node(&text);
            document.append_children(span, &[text]);
            document.replace_node_with(node, &[span]);
        }
    }

    /// 深色时把看不清的颜色改过来：浅色背景调暗，深色的字和边框调亮，色相不变。
    /// 原生渲染器不绘制 CSS filter，所以不能像 WebView 那样把整个正文反色。
    /// 已经是深色背景、浅色字的部分（例如邮件自己的深色样式）保持原样。
    fn apply_dark_colors(&mut self, dark: bool) -> bool {
        let restored = self.restore_light_colors();
        if !dark {
            return restored;
        }
        self.html.resolve(0.0);
        let style = LocalName::from("style");
        let mut changes = vec![];
        for node in self.html.query_selector_all("*").unwrap_or_default() {
            let Some(element) = self.html.get_node(node).and_then(|n| n.element_data()) else {
                continue;
            };
            let value = |property: &str| self.html.resolved_style_value(node, property);
            let mut extra = String::new();
            if let Some(color) = parse_rgba(&value("color")).and_then(dark_foreground) {
                extra.push_str(&format!("color:{color}!important;"));
            }
            if let Some(color) = parse_rgba(&value("background-color")).and_then(dark_background) {
                extra.push_str(&format!("background-color:{color}!important;"));
            }
            for side in ["top", "right", "bottom", "left"] {
                if value(&format!("border-{side}-style")) == "none" {
                    continue;
                }
                if let Some(color) =
                    parse_rgba(&value(&format!("border-{side}-color"))).and_then(dark_foreground)
                {
                    extra.push_str(&format!("border-{side}-color:{color}!important;"));
                }
            }
            if !extra.is_empty() {
                changes.push((node, element.attr(style.clone()).map(str::to_owned), extra));
            }
        }
        let attr = QualName::new(None, ns!(), style);
        let mut document = self.html.mutate();
        let mut originals = Vec::with_capacity(changes.len());
        for (node, original, extra) in changes {
            let value = match &original {
                Some(original) => format!("{original};{extra}"),
                None => extra,
            };
            document.set_attribute(node, attr.clone(), &value);
            originals.push((node, original));
        }
        drop(document);
        let changed = restored || !originals.is_empty();
        self.dark_styles = Some(originals);
        changed
    }

    /// 撤销 [`Self::apply_dark_colors`] 的改动。
    fn restore_light_colors(&mut self) -> bool {
        let Some(originals) = self.dark_styles.take() else {
            return false;
        };
        let attr = QualName::new(None, ns!(), LocalName::from("style"));
        let mut document = self.html.mutate();
        for (node, original) in &originals {
            match original {
                Some(original) => document.set_attribute(*node, attr.clone(), original),
                None => document.clear_attribute(*node, attr.clone()),
            }
        }
        !originals.is_empty()
    }

    fn load_remote_images(&mut self) {
        let source = LocalName::from("src");
        let images = self.html.query_selector_all("img[src]").unwrap_or_default();
        let remotes = images
            .iter()
            .filter_map(|&node| {
                let src = self
                    .html
                    .get_node(node)?
                    .element_data()?
                    .attr(source.clone())?;
                let url = Url::parse(src).ok()?;
                (matches!(url.scheme(), "http" | "https")
                    && url.username().is_empty()
                    && url.password().is_none())
                .then_some((node, url))
            })
            .collect::<Vec<_>>();
        let mut document = self.html.mutate();
        let attr = QualName::new(None, ns!(), source);
        for (node, url) in remotes {
            let alias = format!("lettercue-image:{}", uuid::Uuid::new_v4());
            self.resources
                .remote
                .write()
                .unwrap()
                .insert(alias.clone(), url);
            document.set_attribute(node, attr.clone(), &alias);
        }
    }
}

impl Drop for MailDocument {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
    }
}

impl Document for MailDocument {
    fn inner(&self) -> DocGuard<'_> {
        self.html.inner()
    }

    fn inner_mut(&mut self) -> DocGuardMut<'_> {
        self.html.inner_mut()
    }

    fn handle_ui_event(&mut self, event: UiEvent) {
        let select = matches!(&event, UiEvent::PointerUp(pointer) if pointer.button == MouseEventButton::Main);
        self.html.handle_ui_event(event);
        if select {
            let _ = self.events.unbounded_send(ReaderEvent::Selected);
        }
    }

    fn poll(&mut self, cx: Option<Context<'_>>) -> bool {
        // Dioxus 已把父窗口的 shell provider 交给子文档，此时才发起外部图片加载。
        let loaded = std::mem::take(&mut self.pending_remote);
        if loaded {
            self.load_remote_images();
        }
        // 下载失败的图片和浏览器一样显示说明文字。
        let failed = std::mem::take(&mut *self.resources.failed.lock().unwrap());
        let shown_alts = !failed.is_empty();
        if shown_alts {
            self.show_image_alts(|src| failed.iter().any(|url| url == src));
        }
        // 外层窗口在排版时把深浅色传给正文；切换后（以及新换上说明文字后）重新调整颜色。
        let dark = self.html.viewport().color_scheme == ColorScheme::Dark;
        let recolored = (dark != self.dark_styles.is_some() || (dark && shown_alts))
            && self.apply_dark_colors(dark);
        let changed = self.html.poll(cx);
        if let Some(body) = self.body.and_then(|id| self.html.get_node(id)) {
            let layout = body.final_layout();
            if layout.size.width > 0.0 {
                let height = content_height(layout.size.height, layout.scroll_height());
                if self.last_height != Some(height) {
                    self.last_height = Some(height);
                    let _ = self.events.unbounded_send(ReaderEvent::Height(height));
                }
            }
        }
        changed || loaded || shown_alts || recolored
    }
}

/// 用与实际阅读窗口相同的 Blitz 子文档检查恶意来信。
pub fn native_selftest() -> i32 {
    let email = mail_core::Email::parse(crate::selftest::MALICIOUS_EMAIL.as_bytes())
        .expect("parse the self-test email");
    let source = crate::mail_html::email_srcdoc(&email.html, false, None);
    let (events, _) = futures_channel::mpsc::unbounded();
    let document = MailDocument::new(&source, false, events);
    let mut checks = vec![];
    for selector in [
        "script, iframe, form, input, svg",
        "[onerror], [onload], [onclick], [ontoggle], a[href^='javascript:' i]",
    ] {
        checks.push(serde_json::json!({
            "name": "Disallowed HTML is absent from the message document",
            "ok": matches!(document.html.query_selector(selector), Ok(None)),
            "detail": selector,
        }));
    }
    checks.push(serde_json::json!({
        "name": "The original table cell remains in the message document",
        "ok": matches!(document.html.query_selector("table td"), Ok(Some(_))),
    }));
    let passed = checks.iter().all(|check| check["ok"] == true);
    println!(
        "{}",
        serde_json::json!({ "passed": passed, "checks": checks })
    );
    i32::from(!passed)
}

/// 解析 `resolved_style_value` 给出的 `rgb(…)` / `rgba(…)`，分量为 0–1。
fn parse_rgba(value: &str) -> Option<[f32; 4]> {
    let inner = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let mut parts = inner.split(',').map(|p| p.trim().parse::<f32>().ok());
    let [r, g, b] = [parts.next()??, parts.next()??, parts.next()??];
    let a = parts.next().flatten().unwrap_or(1.0);
    Some([r / 255.0, g / 255.0, b / 255.0, a])
}

fn lightness([r, g, b]: [f32; 3]) -> f32 {
    (r.max(g).max(b) + r.min(g).min(b)) / 2.0
}

/// 色相、饱和度不变，明度反过来并压到 0.1–0.9：白色变成 #1a1a1a，黑色变成 #e6e6e6。
fn flip_lightness([r, g, b, a]: [f32; 4]) -> String {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    let (h, s) = if d == 0.0 {
        (0.0, 0.0)
    } else {
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s)
    };
    let l = 0.1 + 0.8 * (1.0 - l);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let [r, g, b] = [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8);
    if a < 1.0 {
        format!("rgba({r}, {g}, {b}, {a})")
    } else {
        format!("rgb({r}, {g}, {b})")
    }
}

/// 深色时浅色背景的替代颜色；透明或已经够深的背景返回 `None`。
fn dark_background(color: [f32; 4]) -> Option<String> {
    let [r, g, b, a] = color;
    (a > 0.0 && lightness([r, g, b]) > 0.5).then(|| flip_lightness(color))
}

/// 深色时深色文字、边框的替代颜色；已经够浅的返回 `None`。
fn dark_foreground(color: [f32; 4]) -> Option<String> {
    let [r, g, b, a] = color;
    (a > 0.0 && lightness([r, g, b]) < 0.5).then(|| flip_lightness(color))
}

/// 阅读框最矮的高度：一行字的正文加上下边距。
const MIN_HEIGHT: u32 = 48;

/// 正文内容的总高度：`body` 的高度加上超出部分（`scroll_height` 只是超出的那一段，
/// 和网页的 `scrollHeight` 不同）。框在界面上最高为窗口高度的 80%（见 `.frame-wrap`），
/// 更长的正文在框内滚动；这里的上限只防止异常的样式把数值撑得过大。
fn content_height(body_height: f32, overflow: f32) -> u32 {
    ((body_height + overflow).ceil() as u32).clamp(MIN_HEIGHT, 100_000)
}

thread_local! {
    /// 来信正文（按内容区分）上次排版后的高度。
    static HEIGHTS: std::cell::RefCell<std::collections::HashMap<u64, u32>> = Default::default();
}

fn height_key(srcdoc: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    srcdoc.hash(&mut hasher);
    hasher.finish()
}

fn remembered_height(key: &u64) -> Option<u32> {
    HEIGHTS.with(|heights| heights.borrow().get(key).copied())
}

fn remember_height(key: &u64, pixels: u32) {
    HEIGHTS.with(|heights| {
        let mut heights = heights.borrow_mut();
        // 只是排版提示：太多时清空重来，不让它无限增长。
        if heights.len() > 2000 {
            heights.clear();
        }
        heights.insert(*key, pixels);
    });
}

#[component]
pub fn MessageBody(
    srcdoc: String,
    title: String,
    #[props(default)] active: bool,
    #[props(default)] on_activate: Option<EventHandler<()>>,
) -> Element {
    // 时间线重建时（例如点选另一封邮件）先用上次量到的高度排版，恢复的滚动位置才不会被截短。
    let srcdoc_key = height_key(&srcdoc);
    let mut height = use_signal(|| remembered_height(&srcdoc_key).unwrap_or(440));
    let channel = use_coroutine(
        move |mut events: UnboundedReceiver<ReaderEvent>| async move {
            while let Some(event) = events.next().await {
                match event {
                    ReaderEvent::Height(pixels) => {
                        remember_height(&srcdoc_key, pixels);
                        height.set(pixels)
                    }
                    ReaderEvent::Selected => {
                        if let Some(activate) = on_activate {
                            activate.call(());
                        }
                    }
                }
            }
        },
    );
    let allow_remote = crate::settings::remote_images();
    let document = use_memo(use_reactive!(|srcdoc, allow_remote| {
        SubDocumentAttr::new(MailDocument::new(&srcdoc, allow_remote, channel.tx()))
    }));
    let height = height();
    rsx! {
        div { class: "frame-wrap", style: "height:{height}px",
            web-view {
                id: if active { "ld-email-frame" } else { "" },
                class: "msg-frame",
                title,
                "__webview_document": document(),
            }
        }
    }
}
