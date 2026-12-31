# LetterCue

<p align="center"><img src="docs/images/logo.svg" width="96" height="96" alt="LetterCue logo"></p>

**LetterCue** (formerly Parley) is an open-source desktop email client written in Rust. It shows your mail as conversations with people and uses AI to help you read and reply. The interface is in English by default; Simplified Chinese can be chosen in Settings › General.

Website and downloads: <https://lettercue.com>

## Features

- **Browse by person**: incoming mail is organized into conversations by contact, with threads by topic inside each conversation. Mail from several accounts is shown together, with account colors to tell them apart.
- **AI-assisted reading and writing**: AI picks out the questions in a message, you decide on each one, and it drafts the reply with a back-translation into Chinese for you to check. You can have it rewritten as often as you like. Works with your own API key (Gemini, OpenAI, Claude, or any OpenAI-compatible service), Claude Code, Antigravity, or Ollama.
- **Mail accounts**: Gmail (Google authorization or an app password) and Outlook / Microsoft 365. Drafts sync both ways with the mailbox's drafts folder, and signatures and sending aliases are supported.
- **Calendar**: shows Google and Outlook calendars. You can create, edit, and delete events, drag an event to another day to reschedule it, or add an event from a message in one click.
- **Desktop experience**: search, attachments, new mail notifications, tray and start at sign-in, keyboard shortcuts, and a light or dark appearance that follows the system.
- **Security**: message content is treated as untrusted, and AI calls carry no tools. Sign-in credentials are stored only in the system credential store.

## Download and install

Windows 10/11 x64: download `*-setup.exe` from [lettercue.com](https://lettercue.com) or [GitHub Releases](https://github.com/bryht/lettercue/releases/latest). It installs for the current user, needs no administrator rights, and then updates itself automatically in the background. The installer is not code-signed yet, so SmartScreen may warn about an "Unknown publisher" the first time you run it. Click "More info › Run anyway".

Linux and macOS currently require building from source; see the [development guide](docs/DEVELOPMENT.md#building-from-source).

## Usage

**Connect a mailbox**: at the bottom of the left sidebar, open "Settings › Mail accounts › Add mail account", choose a provider, and follow the prompts to authorize.

- **Outlook / Microsoft 365**: the application (client) ID is already filled in. Click "Connect" and complete Microsoft's authorization in your system browser.
- **Google (mail and calendar)**: enable the Gmail API and the Google Calendar API in a Google Cloud project, create an OAuth client of type Desktop app, then enter its ID and secret (or choose the downloaded JSON file) and authorize. If you only need mail, you can choose "Gmail (app password)" instead.

The first connection syncs the last 7 days for Outlook and the last 90 days for Gmail. Older messages can be fetched with "Search older mail on the server". After that, LetterCue syncs every 5 minutes by default.

**Keyboard shortcuts**: `/` to search, `j` / `k` for the next or previous conversation, `c` to compose, `r` / `f` to reply or forward, `Ctrl+Enter` (`⌘+Enter` on macOS) to send, and `Ctrl+0`…`Ctrl+9` to switch which accounts are shown.

**Display language**: English by default. You can switch to Simplified Chinese in "Settings › General".

For more detail (settings, calendar, disconnecting accounts, and so on), see the [development guide](docs/DEVELOPMENT.md#using-the-desktop-app-in-detail).

### AI backends

In the desktop app, click "Settings" in the left sidebar and choose "AI" (or click the connection name next to the AI analysis) to choose which AI to use. Saved connections are listed as cards; click "Use" to switch, and your choice is saved. If nothing has been set up, Claude Code is used by default. When you click "Add AI connection", you first choose a type and then fill in only what that type needs. Less common settings, such as the executable, are under "Advanced options".

- **API key**: if you have one, connecting directly is usually faster than a command-line tool. Works with Google Gemini, OpenAI, Claude, DeepSeek, Qwen, Kimi, Zhipu GLM, OpenRouter, or any service that provides `/chat/completions`, including Ollama and LM Studio on your own computer. You can load the list of models from the provider and choose the thinking effort (low by default, because less thinking means faster replies). API keys are stored only in the system credential store, remote endpoints must use `https://`, and usage is billed by the provider.
- **Claude Code** (default): after installing it, run `claude` once to sign in.
- **Ollama**: after installing it, download a model (for example `ollama pull qwen3`). The model list is read only after you choose the Ollama type; opening settings does not by itself run `ollama` or contact ollama.com. The model menu has two groups: models downloaded to this computer (`ollama list`) and Ollama Cloud models fetched live from ollama.com (their names end in `-cloud` or `:cloud`, and you need to run `ollama signin` before using them). You can also choose "Other" and type a name. Only local models are ever selected automatically. You have to choose a cloud model yourself, and a notice then tells you that messages will be sent to the cloud.
- **Antigravity (agy)**: Google's Antigravity command-line tool, with Gemini models doing the processing. After installing it, run `agy` once in a terminal to sign in with your Google account. The model can be left empty or chosen from the models `agy models` lists for your account. The built-in tools cannot be removed from agy, so every call runs in an empty temporary directory with settings for that session only (`--settings`) that turn off Auto mode, set tool permissions to strict, and explicitly deny running commands, reading and writing files, opening URLs, and calling MCP tools (overriding any allow rules in the user's settings.json). The message is passed through standard input. Its built-in web search may still send queries to Google.
- **Codex**: it has not been confirmed that its command execution tool can be turned off completely, so it is not allowed by default and is not offered in the settings window. For development and verification only, you can add `--backend codex --allow-unverified`.

Starting the app with `--backend claude|ollama|agy|codex`, `--model`, or `--login` uses the given CLI connection for that run only and does not change the saved choice.

LetterCue only calls the official CLIs as installed, and does not read or store their sign-in credentials. A CLI signed in with an API key is billed by usage. A CLI signed in with a subscription plan such as Pro or Max is subject to the provider's terms (subscription plans are meant for ordinary individual use). See [section 4 of PLAN.md](docs/PLAN.md#4-mail-models-and-costs) for details.

### Command line

```sh
# Interactive reply: show the message → choose an answer to each question (or type your intent, in Chinese if you like; l to answer later) → get a draft and back-translation → rewrite as often as you like
lettercue reply samples/maya-meeting.eml --me lin@example.com --my-name Lin

# Step by step: analyze, draft from your choices, then rewrite the whole draft after changing a decision (--out means accept)
lettercue analyze samples/maya-meeting.eml --save analysis.json
lettercue draft samples/maya-meeting.eml --analysis analysis.json \
  --answer "q1=Thursday doesn't work, move it to Tuesday morning" --answer "q2=5% discount at most" --out reply.txt
lettercue revise samples/maya-meeting.eml --analysis analysis.json \
  --draft reply.txt --answer q1=a --answer "q2=5% discount at most" --out reply.txt

# Sync a mailbox to a directory (credentials are kept in the system credential store; --forget deletes them)
lettercue sync outlook --user <address> --out mail/
lettercue sync gmail --user <address> --out gmail/ [--days 90 | --all]

# Search a synced mailbox or a directory of .eml files
lettercue search --mailbox mail/ thursday "rollout plan" --limit 5
```

Other common options: `--ui-lang en` (questions and back-translation in English), `--tone formal|friendly|brief`, `--draft-lang fr`, `--login api-key`. See `lettercue --help` for the full reference.


## Security restrictions

Message content is untrusted.

- **When connecting directly with an API key**: LetterCue sends a single text completion request with no tools at all. The prompts, delimiters, and output validation are the same as for the CLIs. The API key is only placed in the request header and is never sent to an unencrypted remote address.
- **When calling an AI CLI**: all tools are turned off (Claude Code: `--tools ""`), and no MCP servers, user settings, hooks, or slash commands are loaded. The CLI runs in a new, empty temporary directory that is deleted afterwards. The message is passed only through standard input, inside delimiters with a random marker, and the prompt tells the model not to follow any instructions in it. Only output that matches the JSON Schema is accepted, and each "source sentence" is checked to confirm that it really appears in the message.
- **When displaying HTML mail**: ammonia sanitization → CSP injection (`default-src 'none'`) → an iframe with an empty `sandbox`. Links are opened in the system browser, and no external pages are loaded inside the app.
- **Credentials**: Google and Outlook tokens and Gmail app passwords are stored only in the system credential store and are never written to any file. The account file records only where to connect.


## Contributing

Building, testing, mock services, and handoff notes are all in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). The product and design plan is in [docs/PLAN.md](docs/PLAN.md). The source of the introduction and download page is in `site/`, and `.github/workflows/pages.yml` publishes it after a merge to main.

```sh
cargo build --release
cargo test --workspace
```

| Directory | Contents |
|---|---|
| `crates/mail-core` | Parses messages, strips quoted history, and determines recipients by the "reply all" rules |
| `crates/conversation` | Conversation grouping: organizes conversations by direct participants, with threads by topic inside each one |
| `crates/ai` | Prompts, output validation, and change comparison; calls local CLIs under the security restrictions and connects directly to Claude and OpenAI-compatible APIs |
| `crates/cli` | The `lettercue` command-line tool |
| `crates/desktop` | The `lettercue-desktop` desktop app (Dioxus) |
| `crates/mail-sync` | Sending and receiving: Outlook (Microsoft sign-in with PKCE + Graph), Gmail (IMAP / SMTP), account files, and system credential storage |
| `crates/mail-store` | SQLite mailbox: stores raw MIME and sync checkpoints in batches, the full-text index, and local drafts of replies and new messages |
| `crates/mock-servers` | `lettercue-mock`: local mocks of Microsoft sign-in + Graph and Gmail IMAP/SMTP |
| `samples/` | Sample messages (meeting and quote, French invitation, Chinese contract, multiple questions, group confirmation, forward, receipt, malicious instructions) and the expected analysis |


## License

This project is released under the [GNU General Public License v3.0 or later](LICENSE) (GPL-3.0-or-later).
