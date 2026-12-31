# LetterCue development guide

Notes for contributors (and AI agents): building from source, testing, implementation details, and handoff notes. For how to use the app, see the [README](../README.md); for the product and design plan, see [PLAN.md](PLAN.md).

> **Renaming**: the program was formerly named Parley (and Letterdesk before that). The old names remain only where compatibility with old versions requires them: on first start, the old configuration and data directories, the entries in the system credential store, and the mailbox database are moved to the new name (`crates/desktop/src/migrate.rs`, `mail_sync::credentials`, `mail_store`); the headers and signature blocks of old drafts are still recognized; and when upgrading, the installer deletes the old program and replaces the old shortcuts and startup entry (`packaging/windows/lettercue.iss`). The identifiers of events added from messages still end in `@parley` so that they are not added twice. Every Release still includes a `Parley-<version>-x64-setup.exe` (the same installer, also listed in `SHA256SUMS.txt`), the only name that versions from before the rename recognize. However, since the repository became `bryht/lettercue`, v0.1.324 and earlier can no longer update automatically, because they only accept download URLs under `bryht/parley` or `bryht/email-client`. They have to be upgraded once by hand with the installer from [lettercue.com](https://lettercue.com), which installs in place and keeps the data. v0.1.326 and later update normally. Environment variables changed from `PARLEY_*` to `LETTERCUE_*`, and the old names are no longer read.

## Building from source

### Building

Use the latest stable Rust (at least 1.91). Building requires Python 3 (used by Stylo's build script). The desktop interface is drawn by Dioxus Native (Blitz) itself and needs no WebView. Linux needs the X11, Wayland, and fontconfig development packages: `sudo apt-get install libx11-dev libx11-xcb-dev libxkbcommon-dev libwayland-dev libfontconfig1-dev libssl-dev`. The old WebView interface is kept as a fallback and is not released: `cargo build -p lettercue-desktop --features webview` (on Linux this also needs `libwebkit2gtk-4.1-dev libxdo-dev libgtk-3-dev`).

```sh
cargo build --release
```

Windows builds embed the icon and version information in `lettercue-desktop.exe`, which requires `rc.exe` from the Windows SDK (installed with the C++ tools of Visual Studio).

### Windows installer

Requires [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`). In the repository root:

```powershell
cargo build --release --locked -p lettercue-desktop -p lettercue-cli
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /DAppVersion=0.1.0 packaging\windows\lettercue.iss
```

The installer is written to `target\installer\LetterCue-<version>-x64-setup.exe`. It installs for the current user and needs no administrator rights. Official versions are built by GitHub Actions; see "Release" below.


## Testing and mock services


```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

**Mock services**: for developing and testing sending and receiving without real accounts. The three services share one mock mailbox (loaded from `samples/` by default). Their paths and protocols match the real services as closely as possible, so the client only needs a different base address.

```sh
cargo run -p mock-servers --bin lettercue-mock -- --mailbox samples --me lin@example.com
```

On start it prints the address of each service, the mock application ID, and the Gmail app password. In another terminal:

```sh
# Outlook: the mock sign-in completes automatically in the browser
cargo run -p lettercue-cli -- sync outlook --base http://127.0.0.1:8901 \
  --client-id 00000000-1e77-4de5-8000-000000000001 --out mail/
cargo run -p lettercue-desktop -- --mailbox mail/ --me lin@example.com

# Gmail: sync and reply in the desktop app with an account file
echo '{"kind":"gmail","address":"lin@example.com","mock":"127.0.0.1:1143:1025","days":0}' > account.json
LETTERCUE_GMAIL_APP_PASSWORD="abcd efgh ijkl mnop" cargo run -p lettercue-desktop -- --mailbox gmail/ --account account.json
```

You can also use curl directly: `curl imap://127.0.0.1:1143/INBOX -u "lin@example.com:abcd efgh ijkl mnop" -X "UID SEARCH ALL"`. To deliver a new message: `curl --data-binary @samples/receipt.eml http://127.0.0.1:8901/mock/deliver`.

**Linux desktop acceptance scripts**: these drive a real window in Xvfb (first run `cargo build -p mock-servers -p lettercue-cli -p lettercue-desktop`; Python must be able to import the system's `python3-gi`). All of them are part of Linux CI.

```sh
xvfb-run -a -s "-screen 0 1280x820x24" scripts/desktop-send-test.sh
xvfb-run -a -s "-screen 0 1280x820x24" /usr/bin/python3 scripts/desktop-accounts-test.py
xvfb-run -a -s "-screen 0 1280x820x24" /usr/bin/python3 scripts/desktop-search-test.py
xvfb-run -a -s "-screen 0 1280x820x24" /usr/bin/python3 scripts/desktop-compose-test.py
xvfb-run -a -s "-screen 0 1280x820x24" /usr/bin/python3 scripts/desktop-people-test.py   # also needs FFmpeg: checks frame by frame in a screen recording that the contact list does not jump
```

**Security acceptance and prompt regression with real CLIs**: not run by default; the corresponding tool must be installed and signed in on the computer. The first verifies that a malicious message cannot make the CLI create files or leak local files. The second confirms that the analysis of every message in `samples/` still matches `samples/expectations.json`, and must be run after changing the prompts.

```sh
LETTERCUE_LIVE=claude cargo test -p ai --test live_cli -- --ignored --nocapture
LETTERCUE_LIVE=ollama LETTERCUE_LIVE_MODEL=qwen3 cargo test -p ai --test live_cli -- --ignored
LETTERCUE_LIVE=claude cargo test -p ai --test live_samples -- --ignored --nocapture
```


## Using the desktop app in detail

```sh
lettercue-desktop                                     # opens the last mailbox if there are saved accounts, otherwise the built-in samples
lettercue-desktop --backend ollama --model qwen3      # choose the AI backend for this run only (normally chosen in "Settings › AI")
lettercue-desktop --mailbox samples --me lin@example.com   # browse a directory of .eml files or a synced mailbox by person
lettercue-desktop --email samples/maya-meeting.eml    # open just one message
lettercue-desktop --selftest                          # self-test of HTML isolation and sanitization; exit code 0 if everything passes
lettercue-desktop --email samples/maya-meeting.eml --autopilot   # run through the AI flow automatically and print the results to standard output
```

During development, use `cargo run -p lettercue-desktop -- <options>`.

**Settings**: "Settings" at the bottom of the left sidebar opens the settings window, which lists "Mail accounts", "AI", "Message actions", "Keyboard shortcuts", and "General" on the left and reopens at the item viewed last. Background sync pauses while the settings window is open. Settings can also be opened, and the AI changed, while syncing, sending, or AI analysis is in progress, but mail accounts cannot be changed then.

**Calendar**: "Calendar" in the left sidebar can also be opened while syncing, sending, or AI analysis is in progress, with paging through months and creating and editing events working as usual. During mail sync, the calendar's "Refresh" button shows "Syncing…" (sync also refreshes the calendar). When sync finishes, the calendar reloads automatically, and the month being viewed and any event being filled in are kept.

**Reading area**: the height of each message body follows its content, so short messages leave no large blank area. The maximum is 80% of the window height, and longer bodies scroll inside their box.

**Connecting a mailbox**: click "Add mail account" in "Settings › Mail accounts" (shown directly when there are no accounts yet), choose a provider, and then enter the email address and whatever that provider needs. The application (client) ID and the local mail folder are under "Advanced options". If the address appears to belong to another provider (for example hotmail.com entered under Google), the app suggests switching.

- **Outlook / Microsoft 365**: LetterCue's application (client) ID is already filled in. Click "Connect" and complete Microsoft's authorization in the system browser. If you use your own app registration, change it to your own ID in "Advanced options".
- **Google (mail and calendar)**: enable the Gmail API and the Google Calendar API in the same Google Cloud project and create an OAuth client of type Desktop app. For the first connection, enter the email address, then the client's ID and secret (or switch to "Use JSON file" and choose the downloaded client JSON file or paste its path; the form has a button that opens Google Cloud Console). In the system browser, you grant in one step the full Gmail permission needed for IMAP/SMTP, permission to read and write events (`calendar.events`, which cannot change calendar settings or sharing), and permission to read the calendar list. LetterCue verifies the email address through the Gmail API, sends and receives mail through IMAP/SMTP, and shows the calendars in the account's calendar list in "Calendar" (your own, shared, and subscribed ones, except those where only free/busy is visible; all are synced by default and can be unchecked in "Settings › Mail accounts › Calendars"). "Add to calendar" from a message writes directly to the chosen Google calendar (the primary one by default), and adding the same event from the same message again creates no duplicate (adding it after deleting it restores it). Accounts connected before 2026-12-05 authorized only the read-only primary calendar: the primary calendar is shown as usual, and adding an event uses an `.ics` file instead and suggests reconnecting. After reconnecting once in "Settings › Mail accounts", all calendars are shown and events can be added directly. The authorization credentials are stored in the system credential store. When connecting the same account again, the saved client configuration can be reused, so you can simply click "Connect".
- **Existing Gmail accounts**: click "Reconnect" next to the account, choose "Google (mail and calendar)", and keep the original address and cache directory. If you only use mail, you can instead choose "Gmail (app password)" and enter an app password.

The first connection completes one sync, and the account appears in the list only after it succeeds. The first sync covers only the last 7 days for Outlook and the last 90 days for Gmail; older messages can be fetched with "Search older mail on the server". Once downloading starts, the account window shows the number of messages downloaded this time. After an interruption, reconnecting the same account with the original cache directory continues from the batches already committed.

Accounts are listed as cards, where you can reconnect, disconnect, and set each account's signature and aliases. With two or more accounts, you can also give each one a short name (like "Work" or "Personal") and choose a color (by default red for Gmail and blue for Outlook). Mail from several accounts is shown together by default, with the correspondence of one contact on one timeline, and contact rows, the timeline, search results, and the calendar mark the source with the account color. The mailbox switcher at the top of the mail column chooses which accounts are shown: click a mailbox name to see only that one, or check several to see them together. `Ctrl+0` shows all, and `Ctrl+1`…`Ctrl+9` show only the corresponding account. The choice is saved. Hidden accounts keep syncing in the background and notifying about new mail, while search and the folder area include only the accounts shown. Saved accounts sync once when opened, and after that all accounts sync every 5 minutes by default, counted from the end of the last sync (the environment variable `LETTERCUE_SYNC_INTERVAL_SECONDS` changes the interval, and `0` turns it off).

**Disconnecting an account**: "Disconnect" next to an account first asks for confirmation, then deletes the account's sign-in credentials from the system credential store (only those of its own provider; an account with the same address at another provider is not affected), and removes it from the account list. Mail on the server is not affected, and the account can be connected again later. When confirming, you can check "Also delete mail and drafts downloaded to this computer". This option appears only when the cache directory is in the default location, because a local mail folder you chose yourself may contain other files, and the program will not delete it. If the disconnected account was in use, the first remaining account in the list is used instead; if none are left, the app returns to the built-in samples. The steps are credentials, local mail, and account list, in that order. If any step fails (for example because the system credential store is unavailable), the process stops and shows the reason, and the account stays in the list so you can try again.

**Keyboard shortcuts**: `/` to search, `j` / `k` for the next or previous conversation, `c` to compose, `r` / `f` to reply to or forward the current message, and `Ctrl+Enter` (`⌘+Enter` on macOS) to send the message being written. Single-key shortcuts do not work while the cursor is in an input or the composer. The interface follows the system's light or dark appearance.


## Implementation progress (handoff notes)


> This section is the handoff for the next round of work (by a person or an AI agent). **Update this section at the end of every round** (this file, docs/DEVELOPMENT.md): update the milestones and "Recent progress", write down how things were verified and any new problems found, and then adjust "Next steps" to what should be done next. Implementation details of each feature go in "How features are implemented" below.

### Working agreements

- [docs/PLAN.md](PLAN.md) is the reference for product and design decisions. If something disagrees with it, change the plan first and then the code.
- Commit and push directly to `main`, without PRs. Before pushing, run fmt, clippy (`-D warnings`), and all workspace tests locally (see "Testing and mock services"). After pushing, confirm that CI passes on GitHub Actions.
- For changes that involve AI calls, run the security acceptance test once in an environment with a signed-in CLI.
- Write documentation in English. Interface text is provided in English (default) and Simplified Chinese. Code identifiers are in English.

### Milestones

| # | Milestone | Status |
|---|---|---|
| M0 | AI command-line prototype | Done; security acceptance for Ollama, Codex, and the real npm version of `claude` on Windows still to be tested |
| M1 | Desktop interface prototype: composer, HTML mail isolation | In progress: the two high-risk designs have been verified; links, undo, input methods, and the self-test on Windows / macOS still to be verified |
| M2 | Receiving mail and browsing by person (Outlook / Graph, Gmail / IMAP) | Mostly done: everything passes with the mock services, including the "Archive", "Junk", and "Deleted" folder area; real sign-in and first sync with a personal Outlook.com account have passed; real Gmail and Microsoft 365 accounts await acceptance |
| M3 | Sending and draft sync | In progress: replies, new messages, forwards, `mailto:`, two-way draft sync, and sending aliases pass with the mock services; acceptance of sending and drafts with real accounts still to be done |
| M4 | Multiple accounts, Outlook calendar (read-only), signatures, notifications, and tray | Mostly done: multiple accounts, the unified view, per-account signatures, scheduled background sync, Outlook calendar, new mail notifications, and the tray and start at sign-in are implemented; real Outlook calendar authorization, the tray menu, and start at sign-in await acceptance on a real machine, and opening a message by clicking a notification has to wait for the installer to register the app identity |
| M5 | Signed installer, releases on GitHub Releases and winget | In progress: the Inno Setup installer, app icon and identity, uninstall cleanup, and release and winget workflows are done; automatic release on every merge to main and automatic client updates are implemented, and the installer has been tested on Windows 11; code signing awaits SignPath approval, and Windows 10 is still to be verified |
| M6 | Removing the WebView: migrating the whole desktop app to Dioxus Native | Switched: the installer and automatic updates ship only the Native interface and no longer need WebView2; all desktop acceptance runs on Native, and CI runs a startup smoke test on Windows. Spell checking is not offered for now (see section 6 of the [product plan](PLAN.md)). [Migration plan](dioxus-native-migration.md) |

### Recent progress (2026-12-11): calendar usable during sync, body height follows content

- **The calendar is no longer locked during sync** (#68): "Calendar" in the left sidebar is no longer disabled during syncing, sending, or AI analysis. When sync finishes, the mail view is rebuilt (drafts are reloaded, the selected message changed, or an empty mailbox received its first messages). The calendar page used to be rebuilt with it, losing the month being viewed and any event being filled in. The state of the calendar page (month, selected date, loaded events, the form in the event dialog) now lives in the mail session (`calendar::CalendarState`), and the background tasks for refreshing, saving, and deleting are also run by the session, so rebuilding the calendar page does not cancel them halfway. When reloading after a sync, the old content stays visible until the new content is ready, so "Loading events" no longer flashes.
- **Body height follows content** (#67): the native reading box used to take the larger of the height of `body` and the overflow (Taffy's `scroll_height` is only the part that overflows), and messages with their own colors set `body{min-height:100vh}`, so the measured value was always the current height of the box, and the box could only grow. The maximum was also fixed at 1200px. It now takes the sum of the two, and Native's body document forces `html, body { height:auto; min-height:0 }`. The box is at least 48px and at most `80vh` high, and longer bodies scroll inside it.
- **Verification**: `scripts/desktop-calendar-test.py` has a new part: mock Graph slows down the mail delta (new management endpoint `POST /mock/stall-delta`), and while the sync that runs on opening is in progress, the script opens the calendar, goes to the next month, and fills in a new event. After the sync, the dialog and its content are still there, the month is still the next one, and the event can be created as usual. With the state moved back into the mail view, this part fails (the dialog disappears), which confirms that the rebuild really happens. Body height was checked under Xvfb with screenshots of a short message, a short message with its own colors, and a long message.

### Recent progress (2026-12-10): switching to Dioxus Native

The desktop app is pinned to Dioxus `0.8.0-alpha.4`. The Native interface is the default and the only one released, and the installer and winget no longer depend on WebView2. To match the WebView version, `vendor/` contains patches to Blitz (see [vendor/README.md](../vendor/README.md)). They add form submission and required-field validation, password fields, `inert` dialogs, ellipses and `line-clamp`, `placeholder`, `title` tooltips, `outline-offset`, and the activate, focus, and scroll actions of screen readers. The drop-down and the date and time controls with a month calendar are custom-drawn, images that cannot be shown display their alternative text, and switching the display language takes effect immediately. All desktop acceptance passes on Native, with a new calendar acceptance script, `scripts/desktop-calendar-test.py`.

### Recent progress (2026-12-01): composing from an empty mailbox and restoring drafts

The left navigation has only "Mail", "Calendar", and "Settings". The "Compose" button is at the top of the mail column (on the right of the row with the sync button), and pressing C also opens it. An empty mailbox shows this button too, so the first message can be written right away. When there are unsent drafts of new messages or forwards, the home page lists them by subject and recipient, and they can be continued directly. Switching from the calendar back to "Mail" returns to the message being written. Before a saved draft is closed, the last input on screen is read and saved, and if reading or saving fails, the editor stays open.

A blank new message can be closed directly. A new message or forward with content offers "Save and close" or "Delete draft". Before deletion, the subject and recipients are shown, with focus on "Continue editing" by default, and Esc also goes back. A sample window without a local cache directory warns that a draft with content cannot be restored when it is closed.

The Linux desktop acceptance covers composing from the calendar, restoring the same draft, restarting after closing, continuing to edit from the home page of an empty mailbox, and checking the body in mock Gmail's sent folder. The People page is still to be implemented and will be added to the navigation when it is done.

### Windows installer and release process (M5)

**Installer** (`packaging/windows/lettercue.iss`, Inno Setup 6). Installs for the current user to `%LOCALAPPDATA%\Programs\LetterCue` without administrator rights and requires x64 Windows 10 22H2 or later. It contains the desktop program, the command-line `lettercue.exe`, and LICENSE. The Start menu shortcut registers the AppUserModelID `LetterCue.LetterCue`. A desktop shortcut and "start in the tray when signing in to Windows" are optional, and the latter is the same startup entry that the tray menu writes. The interface is drawn by the program itself and does not depend on WebView2. Installing over the same AppId is an upgrade and keeps the tasks chosen before. While running, LetterCue holds the named mutex `LetterCue.Running`, and installing, upgrading, and uninstalling first ask the user to quit from the tray. Uninstalling always removes the startup entry. An interactive uninstall asks in Chinese and English whether to delete local data as well ("No" by default). "Yes" deletes each account's credentials in Windows Credential Manager, `%LOCALAPPDATA%\LetterCue`, and the configuration directory; cache directories the user chose are kept. A silent uninstall keeps the data.

**Program.** The icon is two speech bubbles on a dark green rounded square (the white bubble in front has the fold lines of an envelope), drawn by `crates/desktop/src/icon.rs` (4×4 supersampling anti-aliasing). The tray, the window, and `assets/lettercue.ico` share the same drawing, and a test checks that the ico file matches it. `build.rs` embeds the icon and version information in the exe with winresource. When run from the installation directory (which contains `unins000.exe`), the program declares the AppUserModelID and creates the mutex above, and new mail notifications are shown under the name of the Start menu shortcut. The uninstaller calls `lettercue-desktop --uninstall-cleanup [--remove-data]` for cleanup.

**Release** (`.github/workflows/release.yml`). Every merge or push to main automatically releases a version. The Windows build runs at the same time as CI, and the release is published only after CI passes for that commit; if CI fails, nothing is released. The version number is the "major.minor" of the workspace version plus the number of commits on main (such as `0.1.123`), written to `Cargo.toml` and `Cargo.lock` on the build machine (not committed). The workflow builds the release, signs it if configured, compiles the installer, installs it silently, checks the files, shortcuts, and startup entry, installs over it once in automatic update mode (to confirm that a startup entry that was turned off is not registered again), uninstalls it silently, and confirms that everything was removed. It then generates `SHA256SUMS.txt` and a winget manifest with the installer URL and hash filled in, creates the tag `v<version>`, and publishes the GitHub Release directly (marked as the latest version). If the same version has already been released (for example on a rerun), it is skipped. When unsigned, the release notes mention that SmartScreen will warn about an unknown publisher. The workflow can also be run manually, which only builds and uploads artifacts without releasing. Code signing goes through SignPath (the repository secret `SIGNPATH_API_TOKEN` and three repository variables) and is skipped when not configured. `.github/workflows/winget.yml` submits the manifest in `packaging/winget/` to winget-pkgs with `wingetcreate submit`. Automatically published Releases are created by `GITHUB_TOKEN` and do not trigger it (so that not every merge is submitted to winget); when needed, run it manually and specify the version. It submits only official versions and needs a valid signature and the secret `WINGET_TOKEN`; otherwise it records the reason and skips. The manifest has been checked with `winget validate`.

**Automatic updates** (`crates/desktop/src/update.rs`). Enabled only in the installed version. One minute after starting and every hour after that, it queries the latest official Release on GitHub (drafts and prereleases do not count). "Check for updates" in the tray menu checks immediately and shows the result in the window (already up to date, or the reason for failure). When a newer version exists, it downloads the installer, verifies it with `SHA256SUMS.txt` from the same Release (the download URL must be a Release of this repository), and saves it to `%LOCALAPPDATA%\LetterCue\updates`. Networking uses the system certificate store, and when environment variables such as `HTTPS_PROXY` are not set, the Windows system proxy (manual proxy; PAC is not supported). After the download, "Restart and update" appears at the bottom left of the window and in the tray menu. The update is installed when the user clicks "Restart and update" (shows installation progress and reopens the window afterwards); when the window has been closed to the tray for more than 2 minutes (silent install, then runs in the tray again; drafts are already saved on every edit); when quitting from the tray (silent install); or at the next start or start at sign-in (installs first, then starts in the original way). The installer runs with `/LDUPDATE`: it first waits for LetterCue to exit, does not choose installation tasks again, and at the end (also on failure) reopens the program according to `/LDRELAUNCH`. Each downloaded installer is tried automatically only once; after a failure, it is downloaded again at the next check. "Update automatically" in the tray menu can be turned off, and the setting is saved as `no_auto_update` in `settings.json`.

**Fixed: the program crashed after sync removed a message.** Found while testing the installed version: after a message was deleted on the server, the next sync left fewer messages while the grouping by person (a separate memo) was still the old one, so reply targeting read messages by old index and crashed out of bounds. Messages and grouping are now computed in the same memo. Reply targeting also remembers the identifier of the chosen message and locates it again immediately if it does not match the current list, and reading unread marks by index no longer goes out of bounds. This was reproduced and confirmed fixed in both the debug and the installed version.

**Tested on Windows 11**: silent install, files, the AppUserModelID of the shortcuts, the startup entry, and the uninstall registration; upgrading by installing over an existing version; notifications of the installed version shown as LetterCue (with icon) and the LetterCue icon in the taskbar; and the confirmation and the "delete local data" question of an interactive uninstall ("No" was chosen and the existing account data on the computer was kept), after which the program, shortcuts, startup entry, and registration were all gone.

**Not yet verified, or known limitations**: the release and winget workflows have not run on GitHub yet; the SignPath signing step can only be verified after approval; the interface of the interactive installation wizard. The installer interface is currently only in English (Inno Setup does not include Simplified Chinese), and only the uninstall question is in Chinese and English. Clicking a notification in the notification center still does not open the corresponding message: this needs a registered COM activator, and for now a click only dismisses the notification. The command-line `lettercue.exe` is not added to PATH.

### Several calendars in one account (2026-12-06)

**Choosing which calendars to sync.** Google accounts often have several calendars (family, work, subscribed holidays, and so on), and Outlook accounts can have several too. In "Settings › Mail accounts", the cards of Outlook accounts and of Gmail accounts signed in through Google now have "Calendars". Expanding it lists all calendars of the account (color and name, with the primary calendar and read-only ones marked), and only the checked ones are synced and shown on the calendar page. All are synced by default. A newly checked calendar syncs once immediately, and an unchecked one is removed from the calendar page and the cache right away. If there is no list yet, click "Read calendar list"; afterwards "Refresh calendar list" is available (it signs in through the browser if you are not signed in or the sign-in has expired).

**Choosing where to write by calendar.** The new event form and the "Add to calendar" selector for messages now both choose by calendar: they list the synced, writable calendars of each mailbox, grouped by mailbox (read-only subscribed and shared calendars are not listed), and with only one mailbox they are shown as "calendar · mailbox". The default is, in order: the calendar chosen last in this run, the primary calendar of the mailbox that received the message, and the first writable calendar. In the day details, accounts with several calendars mark which calendar each event belongs to. Events in read-only calendars have no "Edit" or "Delete". An event cannot be moved to another calendar when it is edited.

- Calendar list: Google uses `calendarList` from the Calendar API (preferring a name changed by the user, with the color from `backgroundColor`, and writable when `accessRole` is `owner`/`writer`). Outlook uses Graph `GET /me/calendars` (`canEdit`, `hexColor`, with the default calendar first). The list is stored with the events in `calendar.json` in the mailbox directory, and each event records its calendar (older caches did not, and are treated as the primary calendar).
- The choice is stored in `calendar-choice.json` in the mailbox directory (it records only calendars that are not synced), and background sync, the calendar page, and the command line all follow it. Outlook reads `/me/calendars/{id}/calendarView` for each calendar and writes to `/me/calendars/{id}/events`; Google writes to `/calendars/{id}/events`. Google accounts that earlier authorized only the primary calendar cannot read the calendar list and show only the primary calendar as before.
- The mock Graph service has new `/me/calendars`, per-calendar `calendarView`, and `events` endpoints, and returns 403 for read-only calendars. `crates/mail-sync/tests/calendar.rs` covers listing several calendars, no longer reading a calendar and removing it from the cache once it is not synced, writing to a given calendar, and the message for read-only calendars.

### Creating, editing, and deleting events in the calendar (2026-12-06)

**Managing events by hand.** "New event" at the top of the calendar page and "New" in the day details open the event form: choose which mailbox's calendar to write to (an Outlook account or a Gmail account signed in through Google), and enter the title, start and end (all day can be checked, and the end date includes that day), location, and notes. Every event in the day details has "Edit" and "Delete", and deletion needs a second confirmation.

- A new event is written to the calendar chosen in the form (see "Choosing where to write by calendar" in the previous section). Editing can change the title, time, and location but not the mailbox. The form does not show the notes, and existing notes stay unchanged. If a shared or subscribed calendar in a Google account is read-only, editing and deleting explain why they are not possible.
- Outlook uses Graph `PATCH` and `DELETE /me/events/{id}`. Google finds the calendar by the cached identifier (events outside the primary calendar are cached as `calendar ID/event ID`) and uses `PATCH` and `DELETE` of the Calendar API. Deleting an event that is already gone also counts as success. After writing, the calendar cache in the mailbox directory is updated too, and the change is visible on the calendar page immediately.
- Writing may require signing in (accounts connected earlier with only read permission are asked to reconnect).
- **Dragging to another day (2026-12-23)**: an event in a writable calendar can be dragged from the month view, or from the day details below it, to another day in the month view (including the days of the neighboring months it shows). The local start time and the length stay the same, also across a daylight saving change. Only the time is sent (`SyncConnection::move_event`), so the title, location, notes, and free/busy state are untouched. A bar at the bottom offers "Undo", and Esc cancels a drag. Blitz does not start HTML drag and drop itself, so this uses pointer events (`Drag` in `calendar.rs`). As when editing the time in the form, whether attendees of a meeting are notified is left to the provider (no `sendUpdates` is passed to Google); this has not been checked with real accounts.
- The mock Graph service has new `PATCH` and `DELETE /v1.0/me/events/{id}` endpoints. `crates/mail-sync/tests/calendar.rs` covers editing (keeping an unchanged body, clearing the location, changing to all day), deleting, deleting twice, and cache updates. The unit tests in `google.rs` cover routing by calendar, clearing the location, and the message for read-only calendars.

**Choosing the calendar when adding an event from a message.** Above the event cards from "Make event" and AI analysis there is a new "Add to calendar" selector (shown when there are several writable calendars, or when the mailbox that received the message cannot write to a calendar), so an event can be added to any connected Outlook or Google account, not only the mailbox that received the message. The default is, in order: the calendar chosen last in this run, the mailbox that received the message, and the first writable calendar. After changing the calendar, a card that was already added can be added once more.

### Adding events from messages (2026-12-02)

**Finding events during AI analysis.** When a message mentions a meeting, call, appointment, trip, or other arrangement with a specific date, "AI analysis" lists event cards below the summary, with the title, the time converted to the computer's time zone, the location, and the source sentence.

- **Outlook accounts**: "Add to calendar" writes directly to the default calendar of the replying account with Graph `POST /me/events` and updates the local calendar cache, so the event is visible on the calendar page immediately. The button then changes to "Added". The `transactionId` of an event is computed from the message and the event content, so submitting it again does not create a duplicate. "Export .ics" next to it uses a calendar file instead.
- **Gmail accounts signed in through Google**: "Add to calendar" writes directly to the primary Google calendar and updates the local calendar cache. The event ID is computed from the event identifier, so submitting it again rewrites the same event instead of creating a duplicate. Accounts connected earlier with only read permission use `.ics` instead and are asked to reconnect.
- **Gmail accounts with an app password, and messages opened on their own**: an iCalendar file (`.ics`) is generated and opened with the system's default calendar app (Outlook, Windows Calendar, macOS Calendar, and so on), where the user confirms saving in the import window.
- **Permissions**: sign-in requests `Calendars.ReadWrite` (which includes reading) instead of the earlier `Calendars.Read`. When a token is refreshed, only the level that the token has consented to is requested: read and write, read-only, or none. Accounts that consented only to reading therefore keep syncing mail and showing the calendar as usual. For these accounts, adding an event uses `.ics` instead with a suggestion to reconnect in "Settings › Mail accounts", after which events can be written directly.

- Events and questions come from the same analysis (`Analysis.events`, at most 3), without an extra call. The model gives times as written in the message (`YYYY-MM-DDTHH:MM`, or `YYYY-MM-DD` for all day) and works out "Thursday" or "tomorrow" from the date in the header. If the message states a time zone, the UTC offset is given; otherwise the time is taken to be in the computer's time zone. A meeting proposed at one specific time also counts, while a list of alternative times for the recipient to choose from does not.
- Validation: the date must really exist, an end before the start is treated as not given, an event whose time zone cannot be recognized is dropped (better no event than one at the wrong time), and the source sentence must be found in the message before it is shown. A malformed event drops only that event and does not affect the rest of the analysis, and older model output without `events` still parses.
- When the message's time zone differs from the computer's, the card notes the original time in the message. A timed event without an end lasts one hour by default, and the card says so. The event's notes state which message it came from and the source sentence.
- `.ics` files are generated by `mail_sync::calendar::to_ics` (RFC 5545: UTC times, `VALUE=DATE` for all-day events, TEXT escaping, lines folded at 75 bytes) and written to the `lettercue` subdirectory of the temporary directory. Windows opens them in the default program with `explorer`, macOS with `open`, and Linux with `xdg-open`. Setting `LETTERCUE_OPEN_WITH` uses a given program instead (used in acceptance to record the opened file).
- The command-line `analyze` also lists events. `samples/expectations.json` can give an allowed range for the number of events in a sample (1 for Maya's message, 0 for the receipt).
- The mock Graph service has a new `POST /v1.0/me/events` endpoint (accepts only UTC times, returns 403 without `Calendars.ReadWrite`, and returns the existing event for the same `transactionId`). `calendarView` accepts read-only or read-write permission. `crates/mail-sync/tests/calendar.rs` covers direct writing (timed and all day), no duplicates on repeated submission, cache updates, and "a read-only sign-in reads as usual and is asked to reconnect when adding an event".
- Confirmed on a real Linux desktop:
  - With a fake `ollama`: the cards display correctly, and the `.ics` file generated for Gmail or for a message opened on its own has the right time (15:00 Beijing time → `070000Z`).
  - With a mock Outlook account: "Add to calendar" writes to the calendar after a local PKCE sign-in, the card shows that it was added to the Outlook calendar, and the event can be seen on that day on the calendar page.

### Outlook calendar, new mail notifications, tray, and start at sign-in (2026-12-01)

**Outlook calendar (read-only).** Click Calendar on the left to view events by month (one week per row, starting on Monday), with buttons for the previous month, this month, the next month, and a manual refresh. Each cell lists the first three events of the day, and the rest are shown as "N more". Click a day to see the time, location, and organizer of all its events below the table, or a gray date from the previous or next month to go to that month. Times are converted to the local time zone. All-day events are shown by date and can span several days. Canceled events are struck through, and tentative, away, free, and working elsewhere are marked. With several mailboxes, the source is noted. Gmail accounts signed in through Google also show all calendars of the account, and accounts with an app password show a prompt to connect. While the calendar is shown, the mail columns are hidden and the editor and drafts are kept.

- On every sync, Outlook accounts also refresh the calendar with Graph `calendarView`, covering 42 days before today to 70 days after (enough for the full month tables of this month and the next). It is cached in `calendar.json` in the mailbox directory (written to a temporary file and then renamed) and can be viewed offline. Months outside this range are read from the server directly. Requests carry `Prefer: outlook.timezone="UTC"`, and the interface converts to local time.
- Sign-in additionally requests `Calendars.Read`. The token records the permissions the server granted (`Tokens.scope`). A token refresh requests only calendar permissions that were already granted: if an account that signed in earlier requests a permission it did not consent to, Microsoft refuses the refresh and even mail cannot sync. These accounts therefore sync mail as usual, the calendar shows a prompt to reconnect in "Mail accounts", and it can be read after reconnecting.
- The mock Graph service has a new `calendarView` (UTC, paged) that returns 403 according to the permissions of the access token. A refresh that requests a permission without consent returns `invalid_grant` (AADSTS65001), as Microsoft does. `crates/mail-sync/tests/calendar.rs` covers paging, all-day events, canceled events, the cache, and "an old sign-in syncs mail as usual and reads the calendar after reconnecting".

**New mail notifications.** After a sync, messages that newly appear in the inbox, are unread, and were not sent by the user trigger a system notification: a single message shows the sender and subject, and several are combined as "N new messages". No notification appears while the window is in the foreground, or on the first sync of a mailbox (when it was empty before). Notifications can be turned off in the tray menu, and the setting is saved as `mute_notifications` in `settings.json`. Windows uses Toast; other platforms do not show notifications for now. Until the installer registers LetterCue's own AppUserModelID, notifications borrow PowerShell's identity and appear as "Windows PowerShell".

**Tray and start at sign-in (Windows).** Closing the window minimizes the app to the tray (`WindowCloseBehaviour::WindowHides`), where it keeps receiving mail on schedule. Left-clicking the tray icon brings the window back. The tray menu has: open the main window, sync now, new mail notifications, start at sign-in, and quit. Start at sign-in registers the current program with `--hidden` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, so it runs only in the tray after starting. If the tray icon cannot be created, closing the window quits the app again. On macOS and Linux, closing still quits.

**Single instance.** In a normal start (without development options, `--hidden` allowed), only one copy runs per configuration directory. The first copy holds a file lock on `instance.lock` in the configuration directory and listens on a random port on the loopback address (written to `instance.port`). A second start cannot get the lock, so it sends a `show` request to bring up the existing window and exits. If the second start is also `--hidden` (start at sign-in), it just exits without disturbing the user. Only this one request is accepted, and anything else is ignored. Starts with development options such as `--mailbox` and `--account` are not restricted, so the desktop acceptance scripts run as usual. The interface shown when the list by person is empty also has a "Calendar" entry.

Confirmed on Windows with the mock services: a second start brings up the window minimized to the tray and leaves only one process; the calendar opens from the empty mailbox interface; the weekly calendar view (local time zone, all day, canceled, markers); the reason is shown when reading a week outside the range fails; the process remains after closing the window, and clicking the tray icon returns to the previous interface; starting with `--hidden` shows only the tray icon; and after new mail is synced, the notification appears in the notification center (Do Not Disturb was on at the time, so no banner popped up).

**Not yet verified, or known limitations**: the tray context menu and the registry entry of "Start when I sign in" have not been clicked on a real machine; clicking a notification that borrows PowerShell's identity in the notification center does not return to LetterCue (clicking the banner has not been tested); and calendar authorization with real Outlook.com / Microsoft 365 accounts (organization accounts may need administrator consent).

### Folder area: archive, junk, deleted (2026-12-01)

There are three entries at the bottom of the left column, each with its message count. Opening one lists the folder's messages in the left column, and the reading area shows the original with a "Move to inbox" button ("Not junk, move to inbox" for junk and "Restore to inbox" for deleted mail). While viewing a folder, the reply panel is hidden and the editor and drafts are kept. The folder area can still be opened when the list by person is empty (for example when all mail is archived).

- **Sync**: Outlook adds three delta folders, `archive`, `junkemail`, and `deleteditems`. If a mailbox has no archive (some organization mailboxes), it is skipped and checked again at the next sync. Gmail finds `\Junk` and `\Trash` by SPECIAL-USE, and archived messages are filtered from "All Mail" with `X-GM-RAW "-in:inbox -in:sent -in:drafts -in:chats"`. The time range is the same as for other folders.
- **Storage**: `filed` in the checkpoint records the message keys of each folder and is committed together with that folder's sync. `visit_placed` returns the place of every message (conversations, drafts, or one of the three folders), and the list by person uses only messages in conversations. Draft sync still treats messages in the folder area as originals, so a reply draft keeps syncing after its original is archived.
- **Search**: local search includes archived mail but not junk or deleted mail. Archived results carry an "Archive" mark and open on their own in the reading area.
- **Moving back to the inbox**: Outlook uses `POST /me/messages/{id}/move` (the id changes after the move). For archived mail, Gmail uses `UID COPY` to the inbox, which adds the inbox label; moving it out of "All Mail" would delete the message. Junk and deleted mail use `UID MOVE`. UIDVALIDITY is checked in all cases, and the mailbox syncs immediately afterwards.

`crates/mail-sync/tests/folders.rs` runs the full flow against both mock services. The mock services have new `UID COPY`/`UID MOVE`, Graph `move`, and the management endpoint `POST /mock/file/{id}/{folder}` (moves in place, handy for demos and acceptance scripts). The three folders, moving back to the inbox, and opening an archived message from search results have been tried on Windows.

### First sync progress and resuming after interruption (2026-12-01)

The first Outlook sync commits each page of messages, unread states, the draft index, and the address of the next page to SQLite together, and saves the incremental sync address only after the last page arrives. Gmail takes at most 50 UIDs per batch and records the messages downloaded; when old UIDs need to be cleaned up, it still commits per folder. The account list and credentials are saved after the first sync succeeds, so after an interruption the same mailbox has to be connected again. The desktop button shows the number downloaded this time, counting from zero after a reconnect.

The mock service tests interrupt Outlook on the second page and Gmail at the 51st message, reopen the cache, and check the number of committed messages and what is downloaded next. Resuming after an interruption with real mailboxes is still to be verified.

### Connecting a real Outlook.com account (2026-12-01)

"Mail accounts → connect a mailbox" was tested on the Windows desktop with a personal Outlook.com account. Three problems were found and fixed, after which sign-in, the first sync, and saving the account and tokens all succeeded:

1. **Stuck at "Connecting and syncing…" after authorizing in the browser**: Edge / Chrome first open preconnections that send no request. The old callback listener read connections one at a time and blocked, so an empty connection held it up, the real callback with the authorization code was never read, and the 5-minute timeout did not take effect either. `oauth.rs` now polls all connections without blocking and handles whichever sends complete request headers first. A unit test simulates "an empty connection first, then the callback".
2. **The first sync covered the whole mailbox, taking a long time without progress**: Outlook originally had no time limit. The first delta query now carries `$filter=receivedDateTime ge …`, the last 7 days by default (`DEFAULT_OUTLOOK_SYNC_DAYS`), and later deltaLinks keep the same range. The account file can contain `"days": N`, where `0` means everything (the same meaning as for Gmail, whose default is 90 days). Restoring old-version file names still lists the whole folder. The mock Graph service ignores `$filter`, so the time range only takes effect with the real service.
3. **"The system credential store is unavailable: … longer than platform limit of 2560 chars"**: Windows Credential Manager allows at most 2560 bytes (UTF-16) per entry, and Microsoft's access and refresh tokens together are far larger. `credentials.rs` stores values longer than 600 characters in segments: the main entry `outlook:<address>` records the number of segments, which are stored in `outlook:<address>#0`, `#1`, and so on. When a value gets shorter, extra segments are cleaned up, and when a segment is missing, the user is asked to reconnect. Short Gmail app passwords stay as they are. A unit test verifies this with an in-memory store that has the same 2560-byte limit.

**Not yet verified**: reading tokens back from segmented credentials after a restart and syncing without signing in; background renewal after the access token expires; sending, draft sync, and server search with real Outlook; and Microsoft 365 organization accounts (may need administrator consent).

### Sending aliases and drafts (2026-12-01)

Expand "Aliases" of an account in "Settings › Mail accounts", enter one address per line that is already configured at the mail provider, and save. Browsing by person and "reply all" treat these addresses as the user's own, in both single-account and "All mailboxes" views. Duplicate addresses and the primary address are merged automatically. Recipients in existing drafts are still restored as saved.

When writing a new message, forwarding, or replying, an alias of the current mailbox can be chosen in "From" at the top of the draft. The primary address is the default, and after switching the sending mailbox, the primary address of the new mailbox is used. Local drafts, conflict copies, and mailbox drafts all save the sending address. If another device has not configured the alias yet, the draft shows the original address, and it can be sent after choosing the primary address or configuring the alias on that device.

The Gmail and Outlook mock tests cover restoring drafts on two devices, replying with an alias, keeping the alias in forward drafts, and switching a new message from an alias back to the primary address before sending. Whether real providers deliver from the chosen address is still to be accepted.

### Next steps

The native interface is in place. Continuous reading of rich text bodies still needs to be confirmed in Windows Narrator, and rendering verified in an environment without a hardware GPU. Once a fallback is confirmed to be no longer needed, delete the WebView frontend. See the [Dioxus Native migration plan](dioxus-native-migration.md).

1. Apply to SignPath Foundation for code signing for open-source projects. Once approved, configure the secrets and variables in the repository and sign the official versions.
2. Run the Release workflow manually once to check building the installer and the install and uninstall smoke test on GitHub's Windows runners, then go through a draft Release with a prerelease tag (such as `v0.1.0-rc.1`).
3. Verify clean install, upgrade, and uninstall on Windows 10 22H2, and installing and upgrading through winget (needs a signed version and `WINGET_TOKEN`).
4. Continue the acceptance with real Outlook.com: reusing the sign-in after a restart, background renewal, sending replies and new messages, syncing drafts across devices, and server search; then authorizing and reading the calendar after reconnecting.
5. Accept first authorization, renewal, drafts (including whether Gmail on the web keeps the `X-LetterCue-Draft` header), and replies with real Gmail and Microsoft 365 accounts.
6. Send a test message from each authorized alias of a real mailbox, check From at the receiving end, and check the drafts folder on the web.
7. Check the tray context menu (sync now, notification switch, start at sign-in, quit) and start at sign-in after a reboot on a real machine.
8. Accept the folder area with real Gmail and Outlook: archive, mark as junk, and delete on the web, sync, and then move back to the inbox from LetterCue; confirm that Gmail's `X-GM-RAW` archive query matches the web version.

The remaining M1 items need real Windows / macOS machines, and the three unfinished M0 items can be done at any time in a suitable environment.

### To-do list

**M0** (needs a different environment):
1. Ollama security acceptance: `LETTERCUE_LIVE=ollama LETTERCUE_LIVE_MODEL=<model> cargo test -p ai --test live_cli --test live_samples -- --ignored`, and try `lettercue reply --backend ollama --model <model>`. The main points to confirm are that the output of `ollama run --format json` passes validation reliably and that streaming output shows the body gradually.
2. Codex: needs an OpenAI account. If the command execution tool can be turned off completely and file reading restricted, change `CliKind::Codex.safety()` to `Enforced` and add tests; otherwise keep the default refusal. Also add the explanation of Codex's terms to section 4 of PLAN.
3. Run `live_cli` once on Windows with the real npm version of `claude` (CI already verifies argument passing with a fake `.cmd`).

**M1** (needs real Windows / macOS machines):
1. Links in messages: confirm that on WebView2 / WKWebView, navigation inside the iframe (including the custom scheme `lettercue-mailto:`) reaches the app's navigation handler instead of being handed to the system.
2. Undo/redo: on Linux, Ctrl+Z did not undo text that was just typed. Find the cause and verify on WebView2. Filling in an AI draft and accepting a rewrite clear the browser's undo history, so the app needs to provide its own "undo AI changes".
3. On Windows, composition with a Chinese input method is not interrupted by reading back and writing back; the behavior of `execCommand` on WebView2.
4. Run `--selftest` on Windows and macOS (currently it only runs on Linux CI).

**M3**:
1. Acceptance of delivery from sending aliases with real mailboxes.
2. When Outlook sends a local draft that was never synced and sending fails after the server draft was created, a retry still needs to be linked to that draft.
3. Bcc, and adding your own attachments.

**M4**:
1. Clicking a notification to return to the corresponding message: the installed version already shows notifications under LetterCue's own identity; clicking in the notification center still needs a registered COM activator (ToastActivatorCLSID of the shortcut).
2. Add Linux desktop acceptance scripts for the folder area and the calendar (modeled on `scripts/desktop-search-test.py`, using `/mock/file` and mock calendar events) and include them in CI.

**M5**:
1. A Simplified Chinese interface for the installer (Inno Setup's Simplified Chinese language file is maintained by the community and has to be reviewed before it is added).
2. Automatic updates are implemented and await acceptance on a real Windows machine: downloading, the three times of installation, and reopening after a failed installation. Once code signing is approved, also check the installer's Authenticode signature before installing.
3. Optionally add the command-line `lettercue.exe` to the current user's PATH.

**Other**:
- HTTPS currently uses the Mozilla root certificates built into ureq; the plan is to switch to the system certificate store (company networks often have custom root certificates).
- Search: filter by sender, date, and attachments; index attachment names and contents; load older messages on scrolling; clean up messages downloaded by server search when needed after they are deleted on the server.

### Known issues

- In Linux Xvfb, when xdotool types one character every 2 milliseconds and immediately clicks the next field, the body or Cc has been seen to be incomplete. A control test that waits for the current field to be written before switching passes.
- Option numbers in the interactive `reply` are given by the model (`a`, `b`, and so on). Free text that happens to equal an option number is treated as that option.
- When rewriting, the model occasionally polishes sentences that did not need to change. The comparison shows these changes, and the user decides whether to accept them.
- When a paragraph has formatting and is also rewritten by AI, that paragraph loses its formatting.


## How features are implemented


### AI assistance (`crates/ai`)

- `Assistant::analyze`: judges whether a reply is needed and lists the questions, options, and source sentences. A source sentence must appear in the message, otherwise it is discarded.
- `Assistant::draft`: generates a draft and a back-translation from the decisions. A decision can be an option, a free-text intent (Chinese is fine), or "answer later".
- `Assistant::revise`: rewrites the whole message from the current draft and returns a comparison of changes. It takes the basis of generation, `DraftBasis`, and the prompt marks every question as `[CHANGED]` or `[UNCHANGED]`, so only changed decisions are modified and the user's own edits are kept.
- Streaming output (`draft_streaming` / `revise_streaming`): Claude Code uses `--output-format stream-json --include-partial-messages`, assembles the JSON from `input_json_delta`, and then extracts `body` from the incomplete JSON with `partial_string_field`. Ollama reads the streamed JSON text directly.
- Windows: when the target is an npm `.cmd` batch file, line breaks in the arguments are flattened (`batch_safe_args`). `crates/ai/tests/windows_cmd_shim.rs` uses a fake `.cmd` with the same structure as npm's to verify that arguments with line breaks, quotes, `%`, `&`, and JSON, and Chinese standard input, are passed intact.
- Verified with Claude Code 2.1 on the computer: analysis of the samples; Chinese decisions producing an English draft and back-translation; manual edits being kept when only the meeting decision is changed afterwards; the receipt judged as needing no reply; the French invitation producing a French draft; the regression of all 8 samples matching expectations; and streaming output starting to show the body after about 3 seconds.

- API connections (`api.rs`): `Service` is chosen from the host name. Claude uses its own `/messages` endpoint, because its OpenAI-compatible layer ignores the thinking effort; everything else uses `/chat/completions`. `efforts` lists the thinking efforts a model accepts and `apply_effort` writes each provider's own parameter. If a request is rejected with 400 or 422, `response_format` or the effort is dropped and the request is sent again. `list_models` reads `GET /models`. The default models are in `PRESETS` (`ai_settings.rs`) and were taken from the providers' documentation in December 2026, so check them now and then. Not yet tested with real API keys, only with a mock server.

### Desktop interface (`crates/desktop`)

- **Layout**: navigation and the list of conversations by person on the left, the timeline in the middle, and the reply panel (recipients and composer) on the right. The reply panel is collapsed by default, so the timeline fills the right side while only browsing mail. It expands only after "Reply" is clicked on a message (or `r` is pressed) or a draft is generated in AI analysis, and what was written is kept after "Hide". Going to another message halfway through writing collapses the reply panel and saves the draft as usual; returning to the original message expands it automatically to continue. Forwards work the same way: the panel collapses when switching to another message and reopens on returning to the original.
- **Buttons in the message header**: at the top right of each message, in order, are "Unread / Mark as read", the AI actions, "Reply", and "Forward". "Reply" and "Forward" are fixed system actions. The AI actions are by default "AI analysis" (only on received messages), "Translate", and "Make event", configured in "Settings › Message actions".
- **Message actions** (`actions.rs`): in "Settings › Message actions", check which AI actions to show, change their order with ↑↓, rename them (empty means the default name), or use "Restore defaults" to return to the default three. Built-in actions cannot be deleted, only hidden. "Add action" creates a custom action: after giving it a name and an instruction for the AI (such as "List all amounts and deadlines in the message"), it appears in the message header, and clicking it gives the instruction and the message to the current AI connection and shows the result as text below the message. "Make event" extracts times, locations, and other information from the message (meetings, appointments, trips, deadlines, and so on, at most 5) and lists event cards, which are added with "Add to calendar" after confirmation (with the same rules as events in AI analysis). Both kinds of result can be rerun with "Run again" or dismissed, and are kept per message, so they are still there after switching to another message and back. If nothing was changed, nothing is written to the settings file, and when a saved list lacks a new built-in action, it is added at the end automatically.
- **AI analysis** (`ai_panel.rs`): clicking "AI analysis" on a message makes it the current message and shows the result below its header: the summary, questions, source sentences, and options (including "Answer later" and free-text intent), events, and fields to add a note and choose a tone. If the message's language differs from the display language, "Translate the message" is suggested. Only clicking "Write draft" expands the reply panel, where the draft is written into the composer as it is generated, with a back-translation. If there is already a draft, the button becomes "Rewrite with new choices", which rewrites from the current content of the composer and shows a comparison for the user to "Accept" or "Discard". Messages judged as needing no reply show only a summary, with "Draft a reply anyway" when needed. Analysis results are kept per message and are still there after switching to another message and back. Model calls run on background threads.
- **Translation** (`translate.rs`): clicking "Translate" on a message translates it into the display language with the current AI connection, keeping the original layout. The sanitized HTML is split into paragraphs at block-level tags, and inline tags such as bold, links, and line breaks within a paragraph are replaced with numbered markers `<1>…</1>` and `<2/>` for the model, then turned back into the original tags after translation, so tables, styles, images, and links all stay as they were. Long messages are requested in batches of about 4000 characters, and each batch is shown as soon as it is translated. Afterwards the button becomes "Show original"/"Show translation", and switching does not translate again. Translations are kept per message, and after the display language changes, the message has to be translated again. Translation is a separate call from AI analysis, so analysis is not slowed down by it. If the model omits or adds markers, that paragraph falls back to a translation without inline formatting.
- **Automatic analysis** (section 1 of PLAN): manual by default, so analysis runs only when "AI analysis" is clicked on a message. In "Settings › AI", automatic analysis when a received message is selected can be turned on for the current AI connection. A note explains where the message will be sent (the cloud or this computer), and connections signed in with a subscription plan have an additional notice about the terms. The choice is saved per connection in `LetterCue/settings.json` (in the system configuration directory, which `LETTERCUE_CONFIG_DIR` can override).
- **Isolating HTML messages** (`html.rs`): ammonia sanitization (keeps tables, inline styles, and `<style>`; removes scripts, event attributes, forms, embedded frames, and `javascript:` and `data:` links) → wrapping as a standalone document with a CSP injected (image sources follow "Load remote images automatically" in "Settings › General", on by default) → an iframe with an empty `sandbox`. `--selftest` compares sanitized and unsanitized rendering of a malicious message and confirms that none of the message's scripts ran and that the app page cannot read the content of the iframe.
- **Links in messages**: navigation inside the iframe (`<base target="_self">`) is intercepted by Dioxus's navigation handler and handed to the system browser. `scripts/desktop-link-test.sh` really clicks with xdotool in Linux CI and records the result with a fake browser.
- **Composer** (`composer.rs`): typing, the caret, and input methods are left to contenteditable, and Rust handles the rest, without a JS editor library. Formatting commands go through `document.execCommand`. After every input and completed composition, the HTML is read back and sanitized against an allowlist, and pasted content is sanitized and written back. `html_to_text` generates the plain-text part. When an AI rewrite is accepted, `merge_formatting` aligns paragraphs, and those whose text did not change keep their original HTML.

### Conversation grouping (`crates/conversation`)

Implements "Where a new message goes" in section 2 of PLAN. `group(messages, own addresses)` is a pure function that is recomputed as a whole after every sync:

- A reply follows its parent message and is not split off when Cc changes along the way. If the parent is not available locally, it is grouped by participants.
- A forward whose original message is available locally starts a new conversation and records its source (`forwarded_from`), and later replies to the forward stay in the new conversation. If the original is not available locally, the forward is grouped by participants like a new message.
- A new message is matched by direct participants (the sender and To, without the user and aliases, case-insensitive), and the same conversation is used when only Cc changes. Several addresses of one person are not merged.
- Times are handled in UTC, and a reply follows its parent correctly even when the input order is reversed. Within a conversation, topics are split by standard thread, and `base_subject` strips prefixes such as Re:/Fwd: and their Chinese equivalents.

### Receiving and sync (`crates/mail-sync`)

- **Outlook**: `oauth.rs` uses an authorization code + PKCE, listens for the callback on a random port on the loopback address (non-blocking polling, see "Recent progress"), checks `state`, and refreshes tokens. It requests the delegated permissions `User.Read`, `Mail.ReadWrite`, `Mail.Send`, `Calendars.ReadWrite` (earlier sign-ins may have only `Calendars.Read`), and `offline_access`. The token records the permissions the server granted, and a refresh requests only calendar permissions already granted (see "Recent progress"). The desktop app and the command line include LetterCue's public client ID (which `LETTERCUE_OUTLOOK_CLIENT_ID` can override at build time). `outlook.rs` syncs incrementally with Graph delta per folder (inbox, sent, drafts, and archive, junk, and deleted items), the last 7 days by default the first time, follows nextLink, saves deltaLink, and downloads the raw MIME. When the token has expired or a 401 is returned, it refreshes and retries once.
- **Gmail** (`gmail.rs`): async-imap; finds the inbox, sent, drafts, junk, and trash by SPECIAL-USE. "All Mail" is used only to filter out archived messages with `X-GM-RAW`, to avoid downloading twice. Messages are deduplicated by `X-GM-MSGID` and synced incrementally by UID, and a folder is resynced when its `UIDVALIDITY` changes. The default is the last 90 days. Real Gmail uses TLS on 993/465 (rustls + ring), and plain text is only used for the local mock service.
- **Local storage** (`crates/mail-store`): one `lettercue.sqlite3` per mailbox directory. The raw MIME and the folder's sync checkpoint are committed in the same transaction and rolled back together on error. When an old directory is opened for the first time, its `.eml` files and `sync-state.json` are imported. If old Outlook file names may have lost the original ID, the folder is listed again to recover it.
- **Credentials** (`credentials.rs`): `keyring` 3 (Windows Credential Manager, macOS Keychain, Linux Secret Service), with the service name `LetterCue` and the entries `outlook:<address>` / `gmail:<address>`; long values are stored in segments (see "Recent progress"). The rotated refresh token is saved after every sync. Gmail app passwords are obtained in the order "environment variable `LETTERCUE_GMAIL_APP_PASSWORD` → credential store → prompt" and never placed in command-line arguments. It has been verified with a real gnome-keyring that from the second time on there is no sign-in or password prompt.
- **Account files** (`account.rs`): the JSON contains only connection information, for example `{"kind":"outlook","address":"…","client_id":"…","days":7}` or `{"kind":"gmail","address":"…","mock":"127.0.0.1:1143:1025","days":0}`. The desktop app's `accounts.json` (in the configuration directory) records each account's connection information, cache directory, and signature, and the current view.
- **Unread state**: Gmail queries the unread UIDs of the inbox during sync, and checks UIDVALIDITY and reads the flags to confirm before writing back. Outlook gets `isRead` from the inbox delta response. "Mark as read" updates the local state only after the server confirms it.

### Sending and drafts

- **Replies** (`compose.rs`): lettre generates the MIME, with `Re:` added to the subject, `In-Reply-To` / `References`, a pre-generated `Message-ID`, and plain text + HTML. Outlook uses `createReplyAll` → `PATCH` → send the draft. Gmail sends over SMTP (Gmail saves the message to sent mail automatically).
- **Interrupted sending** (`send.rs`, section 1 of PLAN): on an error or missing confirmation, sent mail is checked by Message-ID, and the result is "sent", "sent (confirmed after checking)", "not sent (can retry)", or "may have been sent".
- **New messages and forwards**: "Compose" at the top left opens the new message panel, and the sending account can be chosen in the "All mailboxes" view. Every message in the timeline has "Forward". Outlook first creates a draft (`POST /me/messages` or `createForward`) and then sends it, and a retry uses the same draft. Gmail builds the forward from the local MIME of the original and attaches its attachments. `mailto:` in messages is rewritten to `lettercue-mailto:` during sanitization, and clicking it prefills a new message according to RFC 6068.
- **Local drafts**: reply drafts are stored in `reply-drafts.sqlite3` in the mailbox directory, and drafts of new messages and forwards in `new-drafts.sqlite3`. They are saved automatically while typing, and the version is checked before saving so that changes from another window are not overwritten. Back up both files together with the mailbox.
- **Mailbox draft sync**: on clicking "Sync" or on a scheduled sync, drafts are written to the provider's drafts folder, and editing can continue on another device. The `remote_new` table in `new-drafts.sqlite3` records the version at the last sync for a three-way comparison: if only the server changed, the server version is used; if both changed, the server version is used and the local one is saved as a separate copy; if the server draft is gone, the local one is deleted if unchanged and kept if changed. Outlook identifies drafts by Graph ID and ETag. Gmail drafts carry an `X-LetterCue-Draft` header; when replacing one, the new version is appended before the old UID is deleted, and after an interruption the next sync completes the cleanup. Server drafts with Bcc, multiple bodies, or attachments that cannot be restored are not imported.
- **Signatures**: set per account in "Settings › Mail accounts" and added automatically to new messages, replies, forwards, and `mailto:` drafts. Switching the sending account replaces an unmodified signature, and AI drafting and rewriting keep the signature block at the end.

### Search

- **Local search**: the search box in the left column queries in the background after a pause of about 0.15 seconds, with results in reverse chronological order and matches highlighted. Clicking a result opens its conversation and expands the message. Archived messages are included (with an "Archive" mark, and opened on their own in the reading area); junk, deleted mail, and drafts are not searched. Every word must appear in the subject, sender/recipient/Cc, or body, case-insensitively. Phrases in double quotes are matched as is, and Chinese and English are both searched by substring.
- **Index** (`mail-store/src/search.rs`): an SQLite FTS5 trigram index, updated in the same transaction as message writes. Words shorter than three characters use LIKE instead. For directories without a database, the same index is built in memory.
- **Server search**: when an account is configured, "Search older mail on the server" is available. Gmail uses `X-GM-RAW` in "All Mail" (excluding drafts), and Outlook uses Graph `$search`. Each account takes the latest 50 messages, downloads only those not available locally, and writes them to the database. Later incremental syncs do not delete them.

### Folder area, calendar, notifications, and tray

- **Folder area** (`desktop/src/folders.rs`): `filed` in the checkpoint records the message keys in archive, junk, and deleted. The desktop app separates these messages from the list by person using the places from `mail_store::visit_placed`. "Move to inbox" goes through `SyncConnection::restore_to_inbox` and then syncs the mailbox.
- **Calendar** (`mail-sync/src/calendar.rs`, `desktop/src/calendar.rs`): `OutlookClient::calendar_view` reads `calendarView` (UTC, paged), and `SyncConnection::sync_calendar` writes the default range to `calendar.json`. The interface divides weeks and days with jiff in the system time zone (including daylight saving time), and decides all-day events by date. Adding events from messages: `OutlookClient::create_event` (`POST /me/events`) and `SyncConnection::add_event` (which also updates the cache), with `calendar::to_ics` generating `.ics` files; conversion and opening in the desktop app are in `desktop/src/event.rs`. chrono has been marked as unmaintained, and cargo-deny does not allow depending on it directly.
- **Notifications** (`desktop/src/notify.rs`): `fresh_mail` compares the messages and inbox unread marks before and after a sync to pick the messages to notify about. Windows shows a Toast with `tauri-winrt-notification`.
- **Tray** (`desktop/src/tray.rs`): the tray-icon that comes with Dioxus; the icon is drawn by code (a white envelope on dark green). "Start when I sign in" writes the current user's Run key with `windows-registry`, with the start option `--hidden`. The menu shows the current version and changes to "Restart and update to x.y.z" once an update has been downloaded.
- **Automatic updates** (`desktop/src/update.rs`): ureq queries `releases/latest`, semver compares versions, and sha2 verifies while downloading. The installer options correspond to `/LDUPDATE`, `/LDRELAUNCH`, and `/LDHIDDEN` in `packaging/windows/lettercue.iss`.

### Release

- **Version**: generated automatically at release time as the "major.minor" of `version` in the workspace `Cargo.toml` plus the number of commits on main (such as `0.1.123`). To raise the major or minor version, change `version` in `Cargo.toml`; the patch part does not matter. The workflow creates the tag `v<version>`.
- **Process**: merge or push to main → `release.yml` builds, signs (when configured), and runs the smoke test while waiting for CI → after CI passes, the Release is published → installed clients download it within 6 hours and update automatically on restart. Submitting to winget requires running `winget.yml` manually (official version with a valid signature).
- **winget manifest**: the templates are in `packaging/winget/`, with the package identifier `LetterCue.LetterCue`, type `inno`, installed per user. `render.ps1` fills in the version, installer URL, and SHA256.
- **Installer AppId**: `{6279795B-95D0-421E-A8DF-DBCD5819449A}`. Upgrades and winget's ProductCode depend on it, so it must not be changed.
