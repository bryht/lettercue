# Migrating the whole desktop app to Dioxus Native: implementation plan

*The migration is complete (2026-12-10): Native is the default and the only released frontend, and the Windows installer and winget no longer depend on WebView2. The WebView frontend remains as the `--features webview` build option for comparison and fallback and is no longer released. All desktop acceptance tests pass under Native.*

## 1. Conclusion and basis

Before the migration, the LetterCue desktop app (`crates/desktop`) used Dioxus 0.7 Desktop and rendered its rsx interface through the system WebView (WebView2 on Windows, WebKitGTK on Linux). The goal of the migration is to render the same rsx components with the Blitz engine of **Dioxus Native**, which uses Stylo to compute styles, Taffy for layout, Parley for text layout, and Vello for painting.

The basis is the comparison prototypes in `prototypes/` (see [prototypes/README.md](../prototypes/README.md) for details; `python3 tools/report.py` generates a visual report):

- **Appearance:** with the app's `style.css` as is, Blitz draws the composer with an SSIM of 0.972 against Chromium. For 6 realistic messages the average is 0.876, with the gap concentrated in 5 fixable CSS features (see section 5.3). egui and Slint are both clearly worse.
- **Composer interaction:** the prototype `prototypes/crates/composer-live` can already be typed in for real. The same script of actions (typing, Pinyin composition and commit, Ctrl+B/I/U, Enter, leaving a list, Backspace, deleting by word, Shift+↓ selection, undo) was compared step by step on Chromium and Blitz. The block structure matches in all 12 steps, with SSIM 0.974–0.991. The median time from each key press to a finished frame is about 3 ms (CPU painting, 1× scale).
- **Chinese input methods:** ibus Pinyin (XIM) on Linux and **Microsoft Pinyin on Windows (150% scale) have both been tested**: the composition underline, caret, and candidate window position are all correct.

The main risk: Dioxus Native is currently at **0.8.0-alpha.4**, one major version newer than the Dioxus 0.7 the app uses now, and an alpha. The plan below verifies the riskiest parts first and keeps the WebView version releasable at any time until the switch is complete (section 4).

## 2. Goals and scope

**Goal:** release a Windows version that does not depend on a WebView, with the same features as the current 1.0 and all of the desktop acceptance tests in CI passing.

**Out of scope:**

- No changes to product features or interface design. `docs/PLAN.md` remains the product reference, and during the migration the app should look and work the same as now.
- No changes to non-interface crates such as `mail-core`, `mail-store`, `mail-sync`, `conversation`, and `ai`; only `crates/desktop` changes.
- macOS is not in the scope of 1.0, and no extra work is done for it.

## 3. What depends on the WebView today

The following comes from an inventory of the code (`crates/desktop/src`, about 19,000 lines). Every item needs a replacement, and section 5 explains them one by one.

| Dependency | Location | How it works now |
| --- | --- | --- |
| Composer | `composer.rs` (8 uses of JS), `selftest.rs` (uses JS to check isolation and formatting commands) | `contenteditable` + `document.execCommand` for formatting; JS reads and writes content; pasted images are read from the clipboard by JS |
| Message body | `folders.rs`, `html.rs`, `inline_images.rs` | After sanitization, placed in the `srcdoc` of an iframe with an empty `sandbox`; CSP forbids scripts and other remote resources; remote images are allowed according to "Settings › General › Load remote images automatically" (on by default) |
| Links in messages | `links.rs` | `<base target="_self">` turns a click into navigation inside the iframe, which the WebView's navigation interception hands to `links::route`; Windows also hooks WebView2's `FrameNavigationStarting` (`webview2-com`) |
| Clicking into a message selects it | `inbox.rs` `FRAME_FOCUS_JS` | The iframe swallows clicks, so JS polls `document.activeElement` |
| Detecting what has been read | `inbox.rs` `BOTTOMS_IN_VIEW_JS` | JS reads card positions and checks whether the bottom has scrolled into view |
| Keeping the scroll position | `inbox.rs` `KEEP_SCROLL_JS` | A MutationObserver restores `scrollTop` before painting |
| Scrolling to a message found by search | `inbox.rs` | JS `scrollIntoView` |
| Keyboard shortcuts | `main.rs` `SHORTCUTS_JS`, `shortcuts.rs` | A global `keydown` listener turns keys into clicks on existing buttons (now in Rust, see phase 1) |
| Dialogs | `newmsg.rs` | `<dialog>.showModal()` / `.close()` |
| Focusing, filling in values, waiting | `newmsg.rs`, `reply.rs`, `ai_panel.rs` | JS `focus()`, assigning values to inputs, waiting with `setTimeout` |
| Window and tray | `main.rs`, `tray.rs`, `instance.rs` | `WindowBuilder` and `Config` from `dioxus::desktop`, hiding to the tray on close, `trayicon` |
| Form controls | Many places | `<select>` (6), `<input type=date/time>` (2 each), `<input type=file>` (1), `<details>` (10), checkbox/radio/password |
| Styles | `style.css` (686 lines) | grid, `position: fixed/absolute`, `::backdrop`, `:focus-visible`, `:focus-within`, `box-shadow`, `line-clamp`, `@keyframes`, `prefers-color-scheme`, and so on |
| Spell checking, screen readers | — | Built into WebView2 |
| Automated tests | `scripts/desktop-*-test.*`, CI | Xvfb + xdotool + AT-SPI (WebKitGTK provides the accessibility tree) |

What does not depend on the WebView and can stay as is: Windows notifications (`notify.rs`, `tauri-winrt-notification`), automatic updates (`update.rs`), uninstalling, the process part of single instance, and all business logic and the component structure of the rsx.

## 4. Overall approach

1. **Keep both frontends in the same crate until the switch is complete.** A Cargo feature chooses the frontend: `webview` (default, the current implementation) or `native`. All components and business code are shared. Only the points listed in section 3 have two implementations, placed in a thin platform layer (suggested: `src/platform/{webview,native}.rs`), and components only call the platform layer. This way the WebView version can be released from main at any time, and the migration never blocks a release.
2. **Remove every `document::eval`.** The Native frontend has no JS. The 18 existing uses of `document::eval` (plus the JS checks in `selftest.rs` itself) become either Rust state and rsx events (most of them) or direct calls on the Blitz document. Converting them to Rust in the WebView frontend first benefits both frontends and shrinks the platform layer.
3. **Make the composer a Blitz custom element.** The document model reuses `crates/editor-model`, and rendering, hit testing, and input methods follow the approach of `composer-live`. Dioxus Native does not forward input method events, so the composer has to connect directly to winit's `Ime` and keyboard events (section 5.2).
4. **Show message bodies as subdocuments.** There is no iframe any more: each message is an independent Blitz document, sanitized by the app's `html.rs`, with resources loaded by the app's own network layer. It allows `data:`, allows remote images according to the existing setting, and rejects everything else. Blitz does not run scripts, so there is no JS sandbox problem, but sanitization still has to stay, because it also removes forms, embedded frames, and dangerous links.
5. **Existing tests decide acceptance.** The desktop acceptance tests depend on AT-SPI. Dioxus Native provides an accessibility tree through AccessKit (also over AT-SPI on Linux), so the aim is for the existing scripts to run on the Native frontend with few or no changes.

## 5. Plan by phase

Each phase is split into small steps that can be pushed to `main` separately (following "Working agreements" in the [development guide](DEVELOPMENT.md): run fmt, clippy, and all workspace tests before pushing, and confirm CI afterwards), and the WebView version can be released at any time.

### Phase 0: Exploration (first, to decide whether this plan can go ahead)

Purpose: before investing a lot of work, settle the version upgrade and several unverified points.

- Upgrade `crates/desktop` to Dioxus 0.8 (the same version as Dioxus Native), with the WebView frontend working as usual under 0.8 and CI all green. If 0.8 has not been officially released yet, weigh the risk of pinning `0.8.0-alpha.x` against waiting for the official release.
- Create the `native` feature and get the app shell to start under Dioxus Native and show the main interface (missing features are allowed), recording crashes and obvious misplacement.
- Settle the following unverified points one by one and write the conclusions back into section 7 of this document:
  - How `<select>`, `<input type=date/time/file>`, `<dialog>` modals, and `::backdrop` actually behave in Blitz (the source shows native implementations for checkbox, radio, and text inputs, while date/time have only an accessibility role and no control).
  - Events not yet implemented in `dioxus-native-dom` (`convert_*` is `unimplemented!`): composition, clipboard, toggle, cancel, selection, image, animation, transition, visible. Confirm whether the events the app uses (`onpaste`, expanding `<details>`) trigger these `unimplemented!` calls and crash.
  - Tray, hiding to the tray on close, and single instance activating the existing window: whether Dioxus Native provides them; otherwise use `tray-icon` and winit directly.
  - Rendering backend: `vello-gpu` (wgpu) by default. Whether it can fall back to the CPU on Windows without a usable GPU (virtual machines, remote desktop) (the prototype uses `vello_cpu`).
  - Installer size, cold start time, and memory, compared with the WebView version.
  - Windows builds need Python 3 (Stylo's build script), which has to be installed in CI and the release workflow.

**Done when:** there is an exploration conclusion (section 7 of this document updated) and a Native shell that starts on Windows. If a conclusion is unacceptable (such as no usable GPU fallback, or excessive size), stop here and decide again.

### Phase 1: Remove JS (shared by both frontends)

Replace JS with Rust in the WebView frontend, one PR at a time, each running all acceptance tests:

| JS | Becomes |
| --- | --- |
| `SHORTCUTS_JS` | Handle `onkeydown` on the root component (keeping the rule that it does not trigger in inputs, the composer, or dialogs) and call the corresponding action functions directly instead of "clicking buttons" |
| `KEEP_SCROLL_JS` | Set the scroll position after getting the element through `onmounted`; under Native, scrolling is node state in Blitz and can be set synchronously, so there is no "draw the top first, then jump" problem |
| `BOTTOMS_IN_VIEW_JS` | Decide in Rust with `onscroll` + element positions (`get_client_rect` from `onmounted`) |
| `scrollIntoView` (search results) | Call `scroll_to` after getting the element through `onmounted` |
| `FRAME_FOCUS_JS` | Once messages are subdocuments (phase 3), click events reach Rust directly; delete the polling |
| `showModal`/`close` and `focus` in `newmsg.rs` | Turn dialogs into a modal layer rendered conditionally in rsx (backdrop + `aria-modal`); focus with `set_focus` from `onmounted` |
| Assigning values to inputs in `reply.rs` | Rust signals record the input, and the recipient controls are rebuilt from the signals when a draft is restored or cleared |
| `setTimeout` in `ai_panel.rs` | `tokio::time::sleep` |
| 8 uses in `composer.rs` | Replaced as a whole in phase 4 |

**Done when:** apart from `composer.rs`, `selftest.rs`, and the message iframe, the code has no `document::eval`, and CI is all green.

**Current progress.** Draft deletion confirmation, recipient focus and field updates, scrolling of search results, and waiting in the AI panel have moved to Rust.

- **Shortcuts.** Both frontends share `shortcuts::mail_action` and the same set of Rust actions (search, navigation of conversations and search results, compose, reply, forward, mailbox switching) and no longer click buttons in the interface. Native takes keys from winit window events. WebView keeps one global `keydown` listener that only forwards keys (`platform/webview.rs`): when focus lands on `body` (for example because the button just clicked was removed), rsx elements receive no keys, and the listener also has to block the default behavior of keys such as Ctrl+0 synchronously. J / K also move through the mail list in the folder area (the original script supported this, Native originally did not), after which Rust moves focus to the selected row. Ctrl/⌘+Enter is handled by `onkeydown` on the reply panel and the new message panel, the same in both frontends.
- **Detecting what has been read.** Both frontends decide in Rust from the mounted positions of the card and the timeline (`get_client_rect`), and `BOTTOMS_IN_VIEW_JS` has been deleted.
- **Still scripted.** Restoring the scroll position in WebView (`KEEP_SCROLL_JS`) stays: `onmounted` scrolls only after a round trip, so when the contact list is rebuilt it would draw the top first and then jump back. Focus detection for the message iframe (`FRAME_FOCUS_JS`) will be deleted together with the iframe after the switch.
- **Acceptance.** `scripts/desktop-keys-test.py` checks the shortcuts above in CI on both frontends, and `desktop-compose-test.py` sends a new message and a reply with Ctrl+Enter.

**Linux regression.** WebView has passed composing, search, timeline, contact list, attachments, accounts, sending, links, and `--selftest`. The first sending acceptance found that fast typing in the Cc field dropped characters. Replies now record input in Rust and rebuild the recipient controls only when a draft is restored or cleared. After the fix, composing, restoring a draft after a restart, and sending all passed when retested. Clippy passes for the whole workspace, and all 259 tests of `cargo test --workspace` pass.

### Phase 2: Native shell and basic interface

**Current progress.** Native's settings page can turn loading of remote images on and off. The sending address, sending mailbox, display language, and target calendar use a custom-drawn drop-down (`platform/native_select.rs`): screen readers see a combo box and a list of options, the keyboard works as in the system drop-down, and clicking elsewhere closes it. Dates and times in the event form use a custom-drawn control (`platform/native_date.rs`): input is lenient (`2027/1/4`, `930`) and changes to the standard form on leaving the field, ↑↓ adjusts by a day or 15 minutes, and the button next to the date (or Alt+↓) opens a month calendar where the arrow keys choose a day. `scripts/desktop-calendar-test.py` checks this against mock Outlook. Switching the display language takes effect immediately, as in WebView (an earlier crash when switching rearranged the whole interface tree no longer occurs in the current version, tested in Xvfb).

- Window: title, icon, size, minimum size, system scaling (winit `scale_factor`; the prototype verified 150%).
- Tray and close behavior (`tray.rs`), single instance (`instance.rs`), and activating the window after a notification is clicked.
- Fonts: on Windows, English uses the system UI font and Chinese falls back to Microsoft YaHei. Confirm that bold Chinese looks right (Blitz does not synthesize bold; Microsoft YaHei has its own bold face; turn on `font-embolden` as a safety net).
- Dark mode: `prefers-color-scheme` follows the system.
- Check `style.css` page by page: lists, timeline, calendar, settings, accounts. Compare with WebView screenshots, record unsupported CSS, and rewrite it (preferably by changing the CSS, otherwise by submitting fixes to Blitz upstream).
- Form controls: handle those that phase 0 confirms are unsupported in the order "switch to a supported control first, then draw our own". Date and time pickers (`calendar_edit.rs`) are expected to need custom drawing, and so will the drop-down if it has no popup layer. File selection uses `rfd` (which is what Dioxus Native's `file-dialog` feature is based on).

**Page-by-page comparison (2026-12-09).** In Linux Xvfb with the same mock mailbox, the conversation, reply, new message, calendar, settings, and search pages were captured in both frontends and compared page by page. Columns, navigation, buttons, tables, and settings forms are largely the same. The following differences have been corrected:

- the search box placeholder now includes the `/` shortcut hint;
- the Native composing area now has the "Write your message…" prompt, and "Plain-text preview" below the body, as in WebView;
- the spacing between the sender, address, and recipients in the message header now matches WebView.

Added later (2026-12-10; see `vendor/README.md` for the changes):

- **Ellipsis.** `text-overflow: ellipsis` and `line-clamp` take effect in Blitz, so text that is too long in the contact list, message headers, and search excerpts ends with "…".
- **Settings page.** Blitz now supports `inert`, so settings and other dialogs cover a dimmed main interface as in WebView, and the interface behind cannot be clicked or reached with Tab.
- **Images that did not load.** When remote images are turned off or fail to download, images with alternative text appear as that text in a dashed box (WebView shows a broken image box and the alternative text).
- **Tooltips and placeholders.** `title` tooltips and the `placeholder` of inputs are both shown, focus rings are drawn outside the control according to `outline-offset`, and unchecked checkboxes have a gray border.

Remaining difference: spell checking (see section 7).

**Done when:** the Native version can do everything except composing and reading message bodies, and a page-by-page comparison with WebView screenshots shows no obvious differences.

### Phase 3: Message bodies

**Current progress.** Native's timeline and folders show sanitized HTML in independent Blitz subdocuments, with support for embedded resources, links in messages, selecting a message by clicking, and adjusting the body height. In the Linux Xvfb tests, the system browser opened, clicking a `mailto:` created a prefilled new draft, and text selected in a body was copied to the system clipboard. With remote images off there are zero requests, with them on only images referenced by image tags are loaded, and external style sheets are always blocked. Native's `--selftest` checks the sanitization of malicious messages, and a newsletter with CID images and a table with borders were checked in a window.

- Subdocuments: one Blitz document per message, embedded in the timeline card, with a height that follows its content. They use the existing sanitized output of `html.rs` (`sanitize_email`, `with_inline_images`). Under Native, the CSP in `wrap_email_document` is implemented by the network layer: allow `data:`; allow `http(s)` images when "Load remote images automatically" is on (the default) and reject them when it is off; treat other remote resources (style sheets, fonts, and so on) the same as the current CSP. `DataUrlOnly` in the prototype `prototypes/crates/email-blitz` can be the starting point.
- Links: handle clicks in the subdocument, and after `links::route` decides, hand them to the system browser or to composing in the app (`mailto:`). Delete the code related to `webview2-com`.
- Selecting and copying: message text can be selected and copied with Ctrl+C (Blitz has text selection; the clipboard needs to be connected).
- Message colors in dark mode (`html.rs` already has rules; confirm that they take effect in Blitz).
- Known gaps in Blitz (confirmed in the prototype): the table `border` attribute draws no border; `border-bottom` on cells is not drawn under `border-collapse: collapse`; `padding` on inline elements is not drawn; two columns with `width="50%"` each are not equal; bold is not synthesized when a bold face is missing. The first two can be handled by rewriting the attributes as inline styles during sanitization. For the rest, submit fixes upstream or accept them.

**Done when:** the messages in `samples/` and the prototype corpus display correctly under Native; `scripts/desktop-link-test.sh` passes; no remote request is made when "Load remote images automatically" is off; and the malicious message check in `--selftest` passes after being rewritten.

### Phase 4: Composer

**Current progress.** Native's composing area uses `crates/editor-model` and supports bold, italic, underline, lists, keyboard and mouse selection, inserting links, clearing formatting, and undo and redo. Copying and cutting put both HTML and plain text on the clipboard, and HTML, plain text, and images can be pasted. When an old draft is restored, inline images are loaded in order and their formats are kept. On Linux, a reply was edited and an image pasted in a real window, and the HTML, plain text, and inline PNG were checked in mock Gmail's sent mail. A reply was sent with Ctrl+Enter in a real window. Native CI covers pasting, copying and cutting a selection, restoring drafts after a restart, and scrolling long drafts. Windows input methods and the clipboard formats of Word and screenshot tools were checked in the acceptance on real Windows machines (section 6).

- Reuse the document and editing operations of `crates/editor-model`. Turn the rendering and hit testing of `composer-live` into a Blitz custom element placed in the rsx composing area.
- When the composer has focus, receive raw winit keyboard and `Ime` (`Preedit`, `Commit`) events through Dioxus Native's `use_window_event` and update the model as in the prototype. After each frame, submit the caret rectangle with `Window::request_ime_update`.
- Not implemented in the prototype but required in the release version: scrolling (including following the caret), caret blinking, copying and pasting plain and formatted content (sanitized with `clean_composer_html`), pasting images (keeping the current scaling and JPEG compression rules), the insert link dialog, clearing formatting, the same shortcuts as now, autosaving drafts, quoting the original in replies, and conversion to HTML and plain text before sending (`html_to_text`).
- Behavior consistent with the existing composer: leaving a list with Enter produces a `<div>` (already aligned in the prototype). Check the rest item by item by comparing prototype scripts (`prototypes/corpus/composer/script.json` can be extended).
- Spell checking: built into WebView2, absent in Native. It has been decided that the Native version will not offer it for now and will not integrate Windows' `ISpellChecker`; see section 6 of `docs/PLAN.md`.

**Done when:** `scripts/desktop-compose-test.py` passes on the Native frontend, and all composing items in the Windows manual checklist in section 6 pass.

### Phase 5: Testing, switching, and release

**Current progress.** Native CI builds on Linux and Windows and provides a program for manual acceptance on Windows and screenshots of the native window. On Windows CI with a taskbar, the self-test, painting of the real window, hiding on close, restoring the same window on a second start, and starting with `--hidden` have passed. AccessKit's AT-SPI adapter is enabled on Linux. The accessibility tree of the Blitz alpha lacks subdocuments, coordinates, and most names, which the patched copy in `vendor/blitz-dom` adds (see `vendor/README.md` for the changes; when upgrading Blitz, first check whether upstream has fixed them):

- subdocuments for message bodies and the composing area are attached to the tree, so links in messages can be found and clicked;
- nodes carry screen coordinates; buttons, links, and headings are named by their content, and inputs are named by their `<label>` and provide their current value;
- controls with `disabled` are reported as unavailable;
- with focus on a button or link, Enter and Space trigger a click as in a browser;
- two upstream problems that could crash the app are fixed: AccessKit panicked when the focused node was not in the tree, and there was a panic when a form control was created and deleted in the same batch of DOM updates.

With the patches, the full WebView composing acceptance `scripts/desktop-compose-test.py` runs on the Native frontend without changes to its steps. Actions sent by assistive technology ("activate", "focus", and "scroll into view" from screen readers) are forwarded by `vendor/blitz-shell` to blitz-dom, which performs them. The form `submit` event, `required` validation, password fields, focus on click, scrolling of subdocuments, and the element positions used to detect what has been read have also been added. All desktop acceptance (the Desktop job in `.github/workflows/ci.yml`) now runs on the Native frontend. Whether a screen reader can read rich text bodies continuously still needs to be verified in Windows Narrator.

- Run `scripts/desktop-*-test.*` and `--selftest` on the Native frontend: confirm that the existing AT-SPI queries can find the accessibility tree provided by AccessKit (names, roles), adding `aria-label` where necessary; `selftest.rs` drives the composer model directly from Rust instead.
- Add Ubuntu and Windows jobs for the Native frontend to CI, with Python 3 installed, and run them alongside the WebView jobs for a while once stable.
- Release: only the maintainer uses the app at present, so there is no separate preview version, and the switch is made directly. `release.yml` builds the Native installer, installs it on Windows, runs the native window smoke test (`scripts/desktop-native-windows-smoke.ps1`), and uninstalls it. The WebView2 dependency has been removed from the installer and the winget manifest. The `webview` feature is kept for a while as a fallback, and CI still runs Clippy on it. Once it is confirmed to be no longer needed, delete it, the `webview2-com` dependency, and the WebView implementation in the platform layer.

**Done when:** the Native version is the default version in winget (done) and the WebView code has been deleted (to be decided).

## 6. Windows manual acceptance checklist

At the end of each phase, check on Windows 10 22H2 and Windows 11, at 100% and 150% scale on each. The maintainer has completed acceptance on real Windows machines with this checklist (confirmed 2026-12-09). Repeat the check at the end of later phases.

- Microsoft Pinyin: composition underline, candidate window next to the caret, committing with Space / number keys, canceling with Esc, clicking elsewhere during composition, deleting composed text with Backspace.
- Composing: typing, selection (mouse drag, double-click, triple-click, Shift+arrow keys), Ctrl+B/I/U, lists, leaving a list, undo and redo, copy and paste (Word, web pages, screenshots), sending.
- Messages: newsletters laid out with tables, Chinese notices, messages with inline images, clicking links (opens the browser), clicking `mailto:` (composes in the app), the "Load remote images automatically" switch.
- Shell: tray, hiding on close, clicking notifications, a second start activating the existing window, dark mode, keyboard shortcuts.
- Screen reader: use Narrator to read out the main buttons, list rows, and composer content.
- Performance: cold start time, scrolling long conversations, continuous typing without lag (prototype baseline: about 3 ms per key press, 1× scale, CPU painting).

## 7. Risks and open items

| Risk | Impact | Response |
| --- | --- | --- |
| Dioxus Native / Blitz is an alpha, and its API will change | Rework when upgrading | Pin the version; isolate Native code in the platform layer; decide in phase 0 whether to wait for the official release |
| Unimplemented events trigger an `unimplemented!` crash | Crashes at run time | Check the events the app uses one by one in phase 0; avoid the affected constructs until upstream fixes them |
| Missing form controls (date, time, drop-down) | Need custom drawing | Now custom-drawn: `platform/native_select.rs`, `platform/native_date.rs` |
| Rendering when no GPU is available | Blank screen in virtual machines and remote desktop | Verify CPU fallback in phase 0; use CPU rendering by default if necessary (prototype data shows it is fast enough) |
| Spell checking disappears | Loss of a feature | Decided not to offer it in the Native version for now (section 6 of `docs/PLAN.md`); reconsider based on user feedback |
| Automated tests depend on WebKitGTK's accessibility tree | Native's names, roles, and actions need new acceptance | AccessKit's AT-SPI adapter is enabled on Linux; gaps in Blitz's accessibility tree and actions are filled by the patches in `vendor/`, and all desktop acceptance passes under Native |
| Installer size and memory | Noticeable to users | Measure in phase 0; Stylo is fairly large, while WebView2 is a system component that does not count toward the installer |

**Phase 0 exploration record (2026-12-08)**

The input method, tray, and window interactions described below as "still to be confirmed on Windows" were checked in the acceptance on real Windows machines in section 6. Rendering without a hardware GPU and the size and memory comparison on Windows are not on that checklist and still need to be measured.

- **Version.** The latest 0.8 on crates.io is `0.8.0-alpha.4`. Both frontends are pinned to this version, with WebView enabled by default. The default WebView passes a compile check on Linux. Native's Blitz dependency declares that it needs Rust 1.91, and WebView's new tray dependency declares Rust 1.90. This was verified with Rust 1.100.1.
- **Window.** Native starts the shared main component directly, verified in Linux Xvfb and Windows CI. The current preview supports reading HTML and editing rich text; see phases 3 and 4 for detailed progress. The Native preview workflow builds the Windows and Ubuntu versions separately, runs the security self-test, and verifies actual painting. The existing release workflow still relies on WebView CI.
- **Differences in the sample interface.** The columns, navigation, and button positions of the main window are largely the same in both frontends. In the Native screenshots, the search box lacks its placeholder, truncated contact names have no ellipsis, and there is no space between the sender, address, and recipients in the message header. See phase 2 for the page-by-page comparison and corrections.
- **Events and controls.** The source confirms that Blitz toggles the `open` attribute of `<details>` and calls the file picker through `file-dialog`. No menu implementation for `<select>` and no date or time picker were found. Draft deletion uses a backdrop rendered conditionally in Rust. The clipboard, composition, toggle, and similar event converters still panic, so the Native editor handles clipboard and composition events directly through window events and the Blitz subdocument. These controls still need to be checked one by one on a real machine.
- **Tray and single instance.** Native on Windows shares the tray menu and single-instance process logic with WebView. After the tray is created successfully, Native turns on `HIDE_ON_CLOSE` in blitz-shell (a patch), so the close button only hides the window and the event loop keeps handling tray events. Without a tray, closing ends the process. Starting with `--hidden` is supported, and the main window stays visible if tray initialization fails. Windows CI has verified hiding on close, activation by single instance, and starting in the background. The taskbar menu and clicking notifications still need to be tested in the installed version.
- **Input methods.** Blitz forwards `Preedit` and `Commit` to the editor subdocument. The Native editor draws the composition underline and submits the candidate window rectangle from the caret position after layout. The actual behavior of Microsoft Pinyin at 100% and 150% system scale is still to be confirmed on Windows.
- **Rendering.** The preview uses `vello-cpu-softbuffer` and has painted successfully in Linux Xvfb. The dependency graphs of the Native builds for the Linux and Windows targets both select only the CPU backend and do not bring in wry, WebKitGTK, or WebView2. Verification in a virtual machine or remote desktop without a hardware GPU is still needed on Windows.
- **Performance and release.** On Linux, each frontend was measured once with the same sample message, both as debug builds with debug information removed. The Native executable is 183 MiB, captured its first frame after about 1.0 second, and its main process has an RSS of about 80 MiB. For WebView the figures are 91 MiB, 2.1 seconds, and 214 MiB. First-frame time includes the overhead of taking the screenshot, and RSS counts only the main process. The Windows installer size, cold start, and memory comparison, and acceptance of the native window and its interactions on Windows 10/11, are all still to be done.

### Running locally

```sh
cargo run --locked -p lettercue-desktop -- --email samples/html-newsletter.eml
# Compare with the WebView frontend:
cargo run --locked -p lettercue-desktop --features webview -- --email samples/html-newsletter.eml
```

Native builds need Python 3 and Rust 1.91 or later. The Linux dependencies are listed in the Desktop job in CI. Use `xvfb-run -a -s '-screen 0 1600x1000x24' sh scripts/desktop-native-smoke.sh` to test the desktop window. The Windows app job in CI uploads `lettercue-windows-screenshot`, a screenshot of the sample message window captured on Windows.

## 8. Prototype code that can be reused directly

| Prototype | Use |
| --- | --- |
| `crates/editor-model` | The composer document model and editing operations, with unit tests |
| `prototypes/crates/composer-live` | Rendering the editing area with Blitz, hit testing, caret rectangles, winit keyboard and input method handling, performance timing |
| `prototypes/crates/email-blitz` | A network layer that allows only `data:`, and off-screen rendering of messages |
| `prototypes/tools/x11-test.sh`, `x11-ime-test.sh` | Driving a real window in Xvfb with xdotool and ibus Pinyin |
| `prototypes/baseline/*.mjs`, `tools/compare*.py` | Methods for comparing with Chromium pixel by pixel and step by step |

Pitfalls met in the prototypes (watch for these during implementation): `set_inner_html` inserts nothing when `DocumentConfig` has no `html_parser_provider`; elements inserted with `set_inner_html` are not in the `get_element_by_id` index; an inline-block takes up one U+FFFC in the laid-out text; `VelloCpuImageRenderer::render` does not clear the previous frame's commands, so call `reset()` before each frame; an inline-block caret needs `pointer-events: none`, otherwise clicking on the caret hits the caret itself.
