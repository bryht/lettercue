use crate::icon;
use dioxus::prelude::*;
use dioxus_native::winit::event::{ElementState, WindowEvent};
use dioxus_native::winit::icon::RgbaIcon;
use dioxus_native::winit::keyboard::{Key, ModifiersState};
use dioxus_native::winit::window::Window;
use dioxus_native::{Config, LogicalSize, NodeHandle, WindowAttributes};
use mail_core::APP_NAME;
use std::sync::Arc;

pub fn launch(app: fn() -> Element, _selftest: bool, _hidden: bool) {
    let window = WindowAttributes::default()
        .with_title(APP_NAME)
        .with_surface_size(LogicalSize::new(1280.0, 820.0))
        .with_window_icon(RgbaIcon::new(icon::rgba(64), 64, 64).ok().map(Into::into));
    let config = Config::new().with_window_attributes(window);
    // 不启用 Dioxus Native 的通用网络加载。应用仍需要 Tokio 来跑定时器。
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("initialize desktop runtime");
    let _guard = runtime.enter();
    dioxus_native::launch_cfg(app, vec![], vec![Box::new(config)]);
}

pub fn watch_message_links() {}

/// 刚挂载的滚动区域：在排版前写入滚动位置。之后的排版会按内容把它限制在可滚动范围内，
/// 所以第一帧就画在原处。`scroll` 会立即按（还没有内容的）旧排版限制到 0。
pub fn restore_scroll_top(node: &MountedData, top: f64) -> bool {
    let Some(node) = node.downcast::<NodeHandle>() else {
        return false;
    };
    node.node_mut().scroll_offset_mut().y = top;
    true
}

pub fn focus_mail_row(root: &MountedData) -> bool {
    use blitz_dom::{ScrollBehavior, ScrollLogicalPosition};
    let Some(node) = root.downcast::<NodeHandle>() else {
        return false;
    };
    let mut doc = node.doc_mut();
    let Ok(Some(row)) = doc.query_selector(".conv-row.selected, .search-row.selected") else {
        return false;
    };
    doc.set_focus_to(row);
    doc.scroll_into_view(
        row,
        ScrollBehavior::Instant,
        ScrollLogicalPosition::Nearest,
        ScrollLogicalPosition::Nearest,
    );
    true
}

pub fn use_mail_keys(
    root: Signal<Option<std::rc::Rc<MountedData>>>,
    on_action: EventHandler<crate::shortcuts::MailAction>,
) {
    let mut modifiers = ModifiersState::empty();
    dioxus_native::use_window_event(move |event, _| {
        let event = match event {
            WindowEvent::ModifiersChanged(current) => {
                modifiers = current.state();
                return;
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                event
            }
            _ => return,
        };
        let Key::Character(key) = &event.logical_key else {
            return;
        };
        let command = modifiers.control_key() || modifiers.meta_key();
        let Some(action) = crate::shortcuts::mail_action(
            key.as_str(),
            command,
            modifiers.shift_key(),
            modifiers.alt_key(),
        ) else {
            return;
        };
        let root = root.peek();
        let Some(doc) = root
            .as_ref()
            .and_then(|mount| mount.downcast::<NodeHandle>())
            .and_then(NodeHandle::try_doc)
        else {
            return;
        };
        if doc
            .query_selector("[aria-modal='true'], dialog[open]")
            .ok()
            .flatten()
            .is_some()
        {
            return;
        }
        if !command && focus_in_field(&doc) {
            return;
        }
        drop(doc);
        drop(root);
        on_action.call(action);
    });
}

/// 焦点在输入框、编辑区或对话框里（按键归它们处理）。
fn focus_in_field(doc: &blitz_dom::BaseDocument) -> bool {
    use blitz_dom::LocalName;
    let mut focused = doc.get_focussed_node_id();
    while let Some(node) = focused.and_then(|id| doc.get_node(id)) {
        if let Some(element) = node.element_data()
            && (matches!(
                element.name.local.as_ref(),
                "input" | "textarea" | "select" | "dialog"
            ) || matches!(
                node.attr(LocalName::from("role")),
                Some("textbox" | "dialog")
            ) || node.attr(LocalName::from("contenteditable")) == Some("true"))
        {
            return true;
        }
        focused = node.parent;
    }
    false
}

/// 主窗口中按 Esc 且没有别的东西要关（对话框、菜单、下拉框、链接栏、输入框中的搜索等）时，
/// 把窗口关到托盘，与点关闭按钮相同。没有托盘时（关闭即退出）什么也不做。
///
/// 窗口事件先于 DOM 事件处理，所以这里看到的是按键之前的界面：菜单这时仍然开着，
/// 不会在 Esc 关掉菜单的同时把窗口也藏起来。
pub fn use_escape_to_tray(root: Signal<Option<std::rc::Rc<MountedData>>>) {
    use dioxus_native::winit::keyboard::NamedKey;
    let window = dioxus_native::use_window();
    let mut modifiers = ModifiersState::empty();
    dioxus_native::use_window_event(move |event, _| {
        let event = match event {
            WindowEvent::ModifiersChanged(current) => {
                modifiers = current.state();
                return;
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                event
            }
            _ => return,
        };
        if event.logical_key != Key::Named(NamedKey::Escape)
            || !modifiers.is_empty()
            || !blitz_shell::HIDE_ON_CLOSE.load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let root = root.peek();
        let Some(doc) = root
            .as_ref()
            .and_then(|mount| mount.downcast::<NodeHandle>())
            .and_then(NodeHandle::try_doc)
        else {
            return;
        };
        let busy = doc
            .query_selector(
                "[aria-modal='true'], dialog[open], [aria-expanded='true'], [role='menu'], [data-dragging]",
            )
            .ok()
            .flatten()
            .is_some()
            || focus_in_field(&doc);
        drop(doc);
        drop(root);
        if !busy {
            window.set_visible(false);
        }
    });
}

pub fn show_window() {
    let window = consume_context::<Arc<dyn Window>>();
    window.set_visible(true);
    window.set_minimized(false);
    window.focus_window();
    window.request_redraw();
}

pub fn window_visible() -> bool {
    consume_context::<Arc<dyn Window>>()
        .is_visible()
        .unwrap_or(true)
}

pub fn window_focused() -> bool {
    consume_context::<Arc<dyn Window>>().has_focus()
}

pub fn redraw() {
    let window = consume_context::<Arc<dyn Window>>();
    // Native alpha 有时在事件处理后、提交 DOM 变更前合并了重绘请求。
    spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(16)).await;
        window.request_redraw();
    });
}

pub fn quit() {
    std::process::exit(0);
}

/// 关闭主窗口即退出时（没有托盘，或不是 Windows）直接结束进程，与托盘菜单的“退出”相同。
/// 否则 Blitz 先销毁窗口再拆掉整个界面和运行时，拆的过程中卡住时进程会留在后台：
/// 没有窗口也不退出，单实例锁仍被占着，再次启动只会请这个进程显示窗口，于是打不开。
pub fn use_quit_on_close() {
    dioxus_native::use_window_event(|event, _| {
        if matches!(event, WindowEvent::CloseRequested)
            && !blitz_shell::HIDE_ON_CLOSE.load(std::sync::atomic::Ordering::Relaxed)
        {
            quit();
        }
    });
}
