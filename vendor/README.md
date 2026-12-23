# Patched upstream crates

| crate | Upstream version | Upstream commit |
| --- | --- | --- |
| `blitz-dom` | 0.3.0-beta.6 (crates.io) | DioxusLabs/blitz `1c447cb07a60249eeed942f080e6985224ed61ac`, `packages/blitz-dom` |
| `blitz-paint` | 0.3.0-beta.6 (crates.io) | DioxusLabs/blitz, `packages/blitz-paint` |
| `blitz-shell` | 0.3.0-beta.6 (crates.io) | DioxusLabs/blitz, `packages/blitz-shell` |
| `blitz-traits` | 0.3.0-beta.6 (crates.io) | DioxusLabs/blitz, `packages/blitz-traits` |
| `dioxus-native-dom` | 0.8.0-alpha.4 (crates.io) | DioxusLabs/dioxus, `packages/native-dom` |

These are referenced by `[patch.crates-io]` in the root `Cargo.toml` and are not part of the workspace. The first commit of each copy is the unmodified content from crates.io, and later commits change only the places listed below; use `git log -p -- vendor/` to see them. Changes in the code are marked "补丁" (Chinese for "patch") or "Patch". When upgrading Blitz or Dioxus, first check whether upstream already has the same change, and if so delete the copy and the patch here.

License: all five crates are published under `MIT OR Apache-2.0`. They are used here under Apache-2.0, and each directory includes `LICENSE-APACHE`.

## blitz-dom

Accessibility tree (`src/accessibility.rs`, the AccessKit tree of Dioxus Native, provided to screen readers and the desktop acceptance scripts through UI Automation on Windows and AT-SPI on Linux):

- Nodes of subdocuments (message bodies, the composer) are attached under their host element, and node IDs are partitioned by host so they do not clash with the main document.
- Element nodes carry layout coordinates (subdocuments add the position of the host's content box), and the window node converts to physical pixels by the scale factor.
- Text nodes carry the byte length of each character, so text fields and the composer can be read through the Text interface. The current value of a single-line input is provided as a text node.
- Names: besides `aria-label`, form controls are named by their `<label>` (`for` or an enclosing `<label>`), and buttons, links, headings, `status`, `alert`, and similar are named by their content. If none of these exist, `title` is used. Links carry their address.
- `<web-view>` (the host element of message bodies) is reported as an iframe.
- `aria-live` (`polite`, `assertive`, `off`) is reported as a live region. `role="status"` defaults to polite and `role="alert"` to assertive, and screen readers announce changes inside them.
- Form controls with the `disabled` attribute are reported as unavailable (upstream only looks at `aria-disabled`).
- When the focused node is not in the tree (hidden, or just removed and not yet blurred), focus is reported on the window. Upstream makes AccessKit panic in this case, which crashes the app.
- Actions requested by assistive technology (`handle_accessibility_action`, called by blitz-shell): "activate" ("invoke" on Windows, do_action in AT-SPI) sends a click to the control, "focus" moves focus, and "scroll into view" scrolls each enclosing scroll container and then the viewport. Buttons, links, checkboxes, options, and so on declare that they can be activated, and focusable elements declare that they can be focused. Upstream neither declares nor performs these actions, so a screen reader cannot activate buttons or scroll off-screen controls into view.

Keyboard and mouse:

- `src/events/keyboard.rs`: pressing Enter with focus on a button or link, or Space on a button, checkbox, or radio button, triggers a click as in a browser (upstream does not handle this, so only the mouse works). It does not trigger while Ctrl, Alt, or Meta is held, or when the app's `onkeydown` called `prevent_default`.
- `src/events/pointer.rs`: as in Chromium, a click focuses the nearest focusable element at that point (a button, an element with `tabindex`, and so on) and clears focus only when there is none (upstream also clears focus when an ordinary button is clicked, after which keyboard actions go nowhere). Focus does not move if the page canceled the `pointerdown` or `mousedown` of this press (the composer toolbar relies on this to keep focus in the editing area).
- `src/selection.rs`, `src/document.rs`, `src/events/pointer.rs`, `src/node/text.rs`: repeated clicks on text select a word (double), the line as laid out (triple), and the paragraph up to the nearest blank line (four or more). Dragging on from such a click extends the selection by the same unit. This applies only where `user-select` is set to something other than `auto` or `none` on the element or an ancestor (message bodies set `text`), so quick clicks on the app's own controls do not highlight their labels. Upstream only selects by dragging, and does not start a drag selection on an element with `user-select: text`.
- `src/events/wheel.rs`: the scroll distance per wheel notch follows the system setting (Windows reads "lines to scroll at a time" at 100/3 pixels per line, the same as Chromium; other platforms use 3 lines). Upstream uses a small fixed value, about five times slower than the WebView. `wheel_notch_px` is exported for the composer that the app draws itself.
- `src/scrolling.rs`, `src/events/mod.rs`: when the wheel can no longer scroll a subdocument (a message body), scrolling is handed to the outer document, like a browser iframe (upstream left a TODO, and scrolling stops inside the body). After scrolling, the document is marked as changed so that the accessibility tree updates its coordinates.
- `src/scrolling.rs` (`reveal_subdocument_before_scroll`), `src/events/mod.rs`: when the wheel is over a subdocument whose body can still scroll in that direction, the outer scroll container is scrolled first. Scrolling down, this continues until the top of the subdocument's box reaches the top of the visible area; scrolling up, until the hidden top of the box is revealed (or the bottom of the box reaches the bottom of the visible area). Only then does the body scroll. Browsers have no such step. Without it, when scrolling from one message to the next, the body takes the scroll first and the view stops with half of each message showing. When an ancestor outside the subdocument has the `data-scroll-anchor` attribute (the message card), the top of that element is aligned instead, so the message header stays at the top of the list.
- `src/events/driver.rs`, `src/events/mod.rs`: wheel events determine the hovered element again from the pointer's current position before dispatch (wheel coordinates for subdocuments are also converted into the subdocument). Upstream reuses the hovered element from the previous frame's layout: when several notches accumulate in one frame, the later ones still go to the body of the previous message, which has already moved away and cannot scroll, so the scroll passes the next message and moves the list directly, which looks like a sudden jump to the end of the list.

Forms:

- `src/form.rs`, `src/events/{keyboard,pointer,mod}.rs`: submitting a form (clicking the submit button, or pressing Enter in a form with only one text field) first checks `required` controls (if one is empty, focus moves to it and the form is not submitted; `novalidate` and `formnovalidate` skip the check), then sends the form a cancelable `submit` event with the form data. Navigation to `action` happens only if `prevent_default` was not called. Upstream navigates directly, and the app's `onsubmit` receives no event.
- `src/mutator.rs`: Dioxus's `initial_value` attribute is treated as `value` (upstream ignores it, so prefilled uncontrolled inputs appear empty).
- `src/node/text.rs`, `src/layout/construct.rs`: `type="password"` inputs are shown as dots with the real content stored separately; form data and `input` events use the real content. Password fields cannot be copied or cut (upstream shows them in plain text).
- `src/node/text.rs`, `src/layout/{construct,mod,damage}.rs`: the `placeholder` of inputs and multi-line text fields gets its own layout, which blitz-paint draws when the content is empty (upstream does not show placeholder text).

Styles and layout:

- `src/stylo/prefs.rs`: turns on Stylo's `text-overflow` and `line-clamp` preferences (upstream turns them off, so `text-overflow: ellipsis` and `line-clamp` are dropped as unknown properties).
- `src/layout/inline/layout.rs`, `src/util.rs`: `line-clamp: N` cuts the height of inline content at line N (blitz-paint draws the ellipsis). Stylo parses `-webkit-line-clamp` only for Gecko, so style sheets also need the standard `line-clamp`.
- `assets/default.css`, `src/document.rs`, `src/accessibility.rs`: as in a browser, the `inert` attribute keeps a subtree from being clicked or selected, keeps both Tab and code from moving focus into it, and leaves it out of the accessibility tree (upstream does not know this attribute, so the interface behind an open dialog can still be used).
- `src/document.rs`: `get_client_bounding_rect` no longer subtracts the element's own scroll offset. Upstream includes it, so a scrolled list reports a shifted position and the app's check for what has been scrolled into view and read goes wrong.

Tooltips: `src/tooltip.rs` (and `src/document.rs`, `src/resolve.rs`, `src/events/driver.rs`) shows `title` tooltips. A tooltip appears after the pointer rests for 0.5 seconds on an element with `title` (or inside one), and disappears when the pointer leaves, on a mouse or key press, or on scrolling. After a press it does not reappear on the same element until the pointer moves elsewhere. While the pointer is inside an iframe, the iframe's own `title` is not shown, as in browsers. The layout is prepared here and blitz-paint draws it on the top layer. Upstream does not show `title`, which leaves icon-only buttons without any description.

Other: the debug assertion in `src/resolve.rs` only checks the layout tree reachable from the root. When a node in a `display: none` subtree is removed while hidden, the upstream assertion panics in debug builds. The layout tree of such subtrees is rebuilt only when they are shown again, and release builds are not affected.

## blitz-paint

- `src/text.rs`, `src/render.rs`: when `overflow` is not `visible` and `text-overflow: ellipsis` is set, text beyond the content box is truncated and "…" is drawn (three periods if the font lacks that character). The last line cut by `line-clamp` also gets an ellipsis. Upstream draws no ellipsis and cuts the text off. Only left-to-right text is handled for now.
- `src/render.rs`: when an input is empty, `placeholder` is drawn in the element's text color at 55% opacity. `title` tooltips are drawn on the top layer of the document with a dark background, below the pointer (or above it when there is no room below), and stay inside the window.
- `src/text.rs`, `src/render.rs`, `src/lib.rs`: the text selection highlight is chosen by the color of the selected text, light green behind dark text and dark green behind light text, so it stands out and stays readable in both themes. Upstream always uses a pale blue, on which the light text of the dark theme cannot be read.
- `src/render/border.rs`: `outline-offset` takes effect, so focus rings can be drawn outside the control (upstream ignores it, and the focus ring hugs the edge or is even clipped).
- `src/render/form_controls.rs`: the border of an unchecked checkbox is neutral gray (as in Chromium), while the fill of a checked one still uses `color`, which the style sheet uses to give checkboxes the theme color. Upstream uses `color` for the border too, so an unchecked box is a colored square.

## blitz-shell

`src/application.rs`: action requests from assistive technology are passed to `handle_accessibility_action` in blitz-dom, then the resulting events are dispatched and the window is redrawn (upstream left a TODO and does nothing).

`src/lib.rs`, `src/application.rs`: adds the `HIDE_ON_CLOSE` switch. When it is on, clicking the window's close button only hides the window (`set_visible(false)`), and the window and event loop keep running. Upstream always destroys the window and exits the event loop. LetterCue turns it on in Windows when the tray is available, so closing the window minimizes it to the tray.

## blitz-traits

`src/events.rs`: adds the `submit` event (`DomEventKind::Submit`, `DomEventData::Submit(BlitzSubmitEvent)`); see the form patches above.

## dioxus-native-dom

`src/dioxus_document.rs`: passes the `submit` event to the app's `onsubmit` and converts the form data to `FormData` values, so `event.get_first(name)` and similar calls work as usual.

`src/dioxus_document.rs`: after rendering, `poll` polls `wait_for_work` once more so that the vdom registers the shell's waker again. Upstream does not register it again after rendering, so later task wake-ups (requests to show the window, timers) never reach the shell. While the window is visible, redraws and window events happen to poll it and the problem is hidden, but once minimized to the tray the window can no longer be brought back.
