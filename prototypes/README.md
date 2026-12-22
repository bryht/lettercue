# Prototypes comparing pure Rust UI options

These prototypes assess whether the two hardest parts of LetterCue (then named Parley) can be reproduced in pure Rust once the WebView is removed:

1. **HTML message bodies** (now: ammonia sanitization + a sandboxed iframe, laid out by the WebView)
2. **The rich text composer** (now: contenteditable, with the WebView handling the caret, selection, and input methods)

Each option renders the same input, and its screenshots are compared pixel by pixel with Chromium (the same engine as WebView2 on Windows).
This is a separate workspace and is not part of the main build.

**Conclusion:** Blitz was chosen, and the plan is to migrate the whole desktop app to Dioxus Native. See [docs/dioxus-native-migration.md](../docs/dioxus-native-migration.md) for the implementation plan (not implemented yet).

## Options

| Directory | Option | Messages | Composer |
| --- | --- | --- | --- |
| `crates/email-blitz` | A · Blitz (the HTML/CSS engine of Dioxus Native) | `email-blitz` | `composer-blitz`: a Rust document model generates HTML, laid out with the app's `style.css` |
| `crates/native` | B · Parley text layout + Vello CPU painting, no HTML engine | `email-native`: reading mode | `composer-native`: custom drawn |
| `crates/composer-egui` | D · egui (screenshots with `egui_software_backend`) | — | TextEdit + LayoutJob |
| `crates/composer-slint` | C · Slint (software renderer) | — | TextInput (plain text only) |
| `crates/editor-model` | The shared composer document model: blocks, formatted text runs, selection, input method preedit, HTML serialization | | |
| `crates/prep` | Uses `crates/desktop/src/html.rs` as is to sanitize the test messages and generate the composer page | | |

The test input is in `corpus/`: 6 messages (`corpus/email`, whose images refer to `corpus/assets` by `cid:`),
plus a composer draft and two states (`corpus/composer`).

## Results (`results/scores.json`)

SSIM (8×8 window, grayscale) / pixel match rate (RGB difference ≤ 24), with Chromium as the baseline:

| | Blitz | Parley custom drawn / reading mode | egui | Slint |
| --- | --- | --- | --- | --- |
| Composer (average of 2 states) | 0.972 / 97.5% | 0.970 / 97.4% | 0.788 / 91.4% | 0.715 / 87.8% |
| Message body (average of 6 messages) | 0.876 / 94.3% | 0.741 / 87.4% (reading mode) | — | — |

Findings that the screenshots do not show:

- `convert_composition_data` in `dioxus-native-dom 0.8.0-alpha.4` is `unimplemented!`, and Blitz has no contenteditable,
  so input methods only work in the built-in `<input>`/`<textarea>`. A custom rich text editor in Dioxus Native currently receives no events from Chinese input methods
  and has to handle winit events itself (see below; verified to work).
- Gaps in Blitz for messages: the table `border` attribute, cell borders under `border-collapse`, `padding` on inline elements, unequal 50% column widths,
  and no synthesized bold when a bold face is missing.
- The screenshots were taken in a Linux container. Chromium follows fontconfig and replaces Calibri/Georgia with metric-compatible fonts, and Blitz does not.
  Headless Chromium draws input method candidate text on a yellow background, while the other options draw an underline.

## Composer interaction tests (after choosing Blitz)

`crates/composer-live`: the content, caret, selection, and input method state live in the `Editor` in `editor-model`. Every change regenerates the HTML of the editing area,
swaps it into the Blitz document with `set_inner_html`, and then relayouts incrementally and paints. Click positions are mapped back to model positions with Blitz's hit testing. The window program uses winit's own event loop
(Dioxus Native does not forward input method events) and displays through softbuffer.

Results (`results/composer-live.json`):

- 14 unit tests in `editor-model`: typing inherits formatting, consecutive typing merges into one undo step, Enter splits paragraphs / leaves a list, Backspace at the start of a block removes the list first, deleting and bolding a selection across blocks,
  composition replaces the selection, deleting Chinese by character, moving / deleting by word, and image blocks.
- Hit round trip 351/351: placing the caret at every character boundary, taking the caret rectangle, and "clicking" it returns to the same position each time. Mouse drag selection, double-click word selection, toolbar buttons, and clicking the right half of a Chinese character are all correct.
- The same script (`corpus/composer/script.json`) was run step by step with screenshots on Chromium's contenteditable and on Blitz. The block structure matches in all 12 steps,
  with SSIM 0.974–0.991. Leaving a list with Enter produces a `<div>` without paragraph spacing, as in Chromium (`BlockKind::Div` in the model).
- From each input to a finished frame: median 2.5–3.2 ms, P90 3.1–4.9 ms (several runs; 672×820 at 1× scale; about 1 ms for layout and about 2 ms for multithreaded CPU painting).
  At 150% / 200% scale, painting time grows with the number of pixels.
- Real window (Xvfb + xdotool): keyboard, mouse, direct input of Chinese characters, and shortcuts all go through the full winit → editor model → Blitz path.
- Real input method (ibus Pinyin over XIM): typing `xiazhousan` produces composition events in turn, the editor shows the candidate text underlined, and Space commits "下周三" ("next Wednesday").
- Blitz / anyrender pitfalls found and worked around: `set_inner_html` inserts nothing when `DocumentConfig` has no `html_parser_provider`;
  elements inserted with `set_inner_html` are not in the `get_element_by_id` index; an inline-block takes up one U+FFFC in the laid-out text;
  `VelloCpuImageRenderer::render` does not clear the previous frame's commands, so painting gets slower and slower without `reset()`.
- Tested on Windows: with Microsoft Pinyin at 150% scale, the composition underline, caret, and candidate window position are all correct.
- Not tested yet: spell checking and screen readers. Not done: scrolling, caret blinking, rich text paste, and the link editing dialog.

To try it on Windows (Stylo, which Blitz depends on, runs Python 3 at build time. If you do not have Python, first run `winget install Python.Python.3.12`,
or set the `PYTHON3` environment variable to the full path of python.exe):

```sh
cargo run -p prep
cargo run --release -p composer-live    # F12 saves a screenshot to out/live/, F2 prints the current HTML, and the terminal prints the time taken by each input
```

## Regenerating

Requires Rust, Node with Playwright's Chromium, and Python 3 (Pillow, NumPy). In this directory:

```sh
cargo run -p prep                       # sanitize the test messages, generate out/docs and the composer page
node baseline/chromium.mjs              # Chromium baseline screenshots
cargo run -p email-blitz --bin email-blitz
cargo run -p email-blitz --bin composer-blitz
cargo run -p native --bin email-native
cargo run -p native --bin composer-native
cargo run -p composer-egui
cargo run -p composer-slint
python3 tools/compare.py                # score, write out/scores.json and difference images
cargo test -p editor-model             # unit tests of editing operations
cargo run -p composer-live --bin composer-script   # composer script test (Blitz), hit round trip, timing
node baseline/composer-script.mjs       # the same script on Chromium
python3 tools/compare_script.py         # compare step by step, write out/script/compare.json
tools/x11-test.sh                       # real X11 window (needs Xvfb, xdotool, ImageMagick)
tools/x11-ime-test.sh                   # real input method (also needs ibus, ibus-libpinyin, dbus-x11)
python3 tools/report.py                 # generate the comparison report out/report/index.html
```
