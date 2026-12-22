# LetterCue · Plan for a desktop client for English email

*The desktop prototype can currently receive mail, browse it by person, and reply. Provider integration has been covered with mock accounts.*

LetterCue is for people who handle English email every day. After opening the app, users can find their correspondence by person, see what a message needs them to decide, make their choices with a click, and then edit and send the reply directly. Users who are fluent in English can work entirely in English. Those who need language support can expand a translation, express their intent in Chinese, or check a Chinese back-translation of the English draft.

**LetterCue is free, open-source software released under GPL-3.0-or-later. Windows 1.0 is distributed through GitHub Releases and winget.** Mail is cached on the user's computer. AI is called primarily through command-line tools (CLIs) on the user's computer, and choosing a direction, reading translations, and revising drafts all happen in the mail interface. Users can also choose a direct connection with their own API key. Version 1.0 supports x64 computers running Windows 10 22H2 or later and Windows 11, with an interface in English (default) and Simplified Chinese.

## 1. How a message gets answered

The Maya example can be tried the first time the app is opened. The message, reply directions, and demo draft all ship with the client, so there is no need to connect a mailbox or configure a model. Maya asks in her English email: "Can we meet Thursday at 3 pm? Can you give a 10% discount on the pilot quote?"

1. **Open Maya's conversation.** The message keeps its original text and headers. Below it are the two questions, the meeting and the discount, with their options. Users can click back to the source sentence to check.
2. **Make your own decisions.** When the user clicks "Suggest another time", a draft appears right below the message, where it can be edited in place and sent. Going on to choose a discount cap, or adding "move it to next Tuesday, 5% off at most", completes the same draft. Questions that cannot be settled yet can be marked to answer later. Users can also click the ordinary Reply and write the message themselves.
3. **Check, then send.** This English reply can be edited directly. It should clearly say "whether next Tuesday works" and "a discount of up to 5%", keeping the difference between a proposal and a commitment. The user confirms the To and Cc recipients and the body before sending, or closes the conversation and continues later.

After connecting a real mailbox, users can read, write by hand, and send as normal even if no model has been configured. Once the chosen AI connection supports background calls and is ready, the client can automatically prepare options for new messages in any language that need a reply. Automatic analysis is not simply turned on by default: when a user adds an AI connection for the first time, the client asks whether to turn it on and explains which parts of a message will be sent to which model provider (or, for a local model, that processing happens on the computer). Users who decline can still generate options by hand when they open a message, and can turn the feature on or off in settings at any time. Old messages already in the mailbox before the AI was connected are not analyzed automatically, only when the user opens them. Options use the interface language, and drafts use the language of the current message by default. The reply area shows the language in use, and users can switch it by hand. Generation starts as soon as the user clicks a direction, so the interface needs no dedicated AI entry point, generate button, or source label. The ordinary "Draft" mark means the message has not been sent yet.

**Reply all by default.** Recipients are determined from the message being answered, using the reply address given in the original (such as Reply-To, if present) and removing the user and duplicate addresses. The editable To and Cc fields are shown at the top of the draft. When Maya writes to you with Alex in Cc, the default reply goes to Maya with Alex in Cc. If Alex is removed, that choice is kept while the user goes on choosing directions, editing the body, or expanding the window.

**The user's own edits come first.** If the user clicks a new option after a draft has been generated, AI rewrites the whole draft based on its current content (including the user's own edits) and is asked to keep the parts the user changed. The rewrite does not overwrite the draft directly. It is shown as a comparison of changes that the user accepts or discards. For example, if the user changes the discount from 5% to 3% and then chooses another meeting time, only the meeting sentence should appear as changed. If the user later chooses "Accept 10%", the comparison marks "3% → 10%", and the user decides whether to accept it.

**When a new message arrives.** When a new message arrives in the same thread, the old reply options are dropped and the client automatically generates options for the latest message. An existing draft is left as it is. The user can keep editing it, or click a new option to update it through the comparison described above.

**When a draft is changed elsewhere.** If the same draft is also edited in another client, such as Gmail or Outlook on a phone, the version at the mail provider wins. If LetterCue still has changes that were not uploaded, it saves a separate local copy, and the user decides which one to keep.

**When sending is interrupted.** If the network drops after the user clicks send, the message is kept and shown as "Confirming whether it was sent". Once the connection is back, the client checks the provider's sent mail. If the message was sent, the status is updated. If it failed, "Retry" is offered. If it still cannot be determined, "May have been sent" is shown, and the user decides whether to send again.

![Current reply design: Tuesday's message adds a Cc, and reply directions appear right below the message](images/inline.png)

## 2. What a conversation shows

**Navigation.** The far left has only three entries: Mail (the list by person and conversations), People (contacts), and Calendar (events, see section 3). Version 1.0 has no Files.

**Multiple accounts.** Version 1.0 can be signed in to several mail accounts at once, and the list by person combines the correspondence of all accounts. Each account has a color and an optional short name that mark the source in the list and the timeline. The switcher at the top of the mail column can show just one or a few accounts, and hidden accounts keep syncing and notifying. Replies are sent by default from the account that received the message, and the sending address (including that account's aliases) can be changed at the top of the draft.

**Find people on the left.** Each row stands for the correspondence with one person or group of people and shows an avatar, name, time of the latest exchange, and unread state. A single person has one avatar, and a group has a combined avatar, leaving out the user's own addresses and aliases. Direct participants (the sender and the others in To) use the main avatars, while people who are only copied use small avatars on a second line, labeled `Cc`. The suggestion is to show roles according to the latest message sent or received. Direct participants beyond the first two can be collapsed into a count that expands to show everyone.

The three rows in the figure compare avatar styles. A message written only to Maya and one written to Maya with Alex in Cc are the same row at two different exchanges.

![Contact display example: Alex's avatar is side by side when a direct recipient, and on the Cc line when copied](images/cc.png)

**See the exchange on the right.** Received messages, sent messages, and drafts appear on one timeline. Messages the user sent are on the right with a light background and a "Sent" mark, and received ones are on the left, marked "Received". In the left column, an arrow shows whether the latest message was received (↙) or sent (↗), and messages the user sent are shown as "Me → recipient" in search results and folder lists. Every message has its own From, To, and time, and shows its own Cc if it had one. If Maya writes only to you on Monday and adds Alex in her reply on Tuesday, Monday's message still shows only you. Long lists of names can be collapsed, and expanded to see full addresses. Every message is shown in its original layout by default. When a body is longer than its box, the message's own scroll bar scrolls first, and once it reaches the end the message list scrolls on to the next messages. Clicking anywhere on a message (including the body) makes it the current message, and the list stays where it is instead of jumping to the top. While only browsing, no composing area is shown. It opens on the right only after "Reply" or "Forward" is clicked on a message. If the user goes to another message halfway through writing, the composing area closes and the draft is kept, and it opens again automatically on returning to the original message. To see only the newly written content of a message without the quoted history, click "Show new content only" (or "Show plain text" for messages without quoted history), then "Show original formatting" to switch back. This choice is kept after clicking other messages.

**HTML and images.** Inline images attached to a message are shown directly, and remote images load automatically by default. Users can turn off automatic loading of remote images in settings and load them by hand for each message instead. A note next to the setting explains that loading remote images may reveal to the sender when the message was read. Scripts in message bodies are always disabled, and bodies are isolated from the desktop app's interfaces.

**Topics and what a reply answers.** The same group of people can discuss a quote and a meeting at the same time. The right side separates topics by subject and can be filtered by topic. When the user clicks reply under a message, the composer shows which topic it belongs to, and AI reads only that message's thread. The general reply entry at the bottom of the conversation answers the latest message by default. Long messages can be shown as a summary card that opens to the full text.

**Folders.** The list by person is made up of the inbox, sent mail, and drafts, so the left column has no Inbox, Sent, or Drafts entries. A compact folder area at the bottom of the left column has only three entries, "Archive", "Junk", and "Deleted", for viewing and restoring those messages. Notifications, receipts, newsletters, and mailing lists also stay in the list by person and are shown like ordinary contacts.

**Search.** The first sign-in syncs the last 90 days of mail. Attachments are downloaded when opened, and older messages load on scrolling. Search looks in the local cache by default, and "Search older mail on the server" is offered below the results.

**Where drafts are.** Drafts stay in the conversation by default, with editable To, Cc, and body. When more room is needed, clicking "Expand" opens a full composing window. Both views share the same draft, and switching keeps the recipients, Cc, and written content. The suggestion is to mark "Draft" on the contact row. A new draft without recipients can be restored from the "Compose" entry. The client still syncs with the folders at the mail provider.

### Where a new message goes

| Incoming message | Conversation |
|---|---|
| A reply to a known message | Follows its parent message. It stays in the original conversation even if someone is added to Cc along the way, and every message keeps its own list of names. |
| A forward of a known message | Starts a new conversation with a link back to the source. Later replies to the forward stay in the new conversation, even if the original participants are copied again. |
| A forward whose original is not in the mailbox | Grouped by direct participants, like a new message. For example, when Maya forwards a message someone else sent her, it goes under "Maya". |
| A new, separate message | Matched to a conversation by direct participants (the sender and To, without the user and aliases). If only Cc changes, the same row is used. For example, a separate message to Maya that copies Alex for the first time still goes under "Maya", and its header shows `Cc Alex`. |
| The user is only in Cc | Also grouped by sender and To. A message from Maya to Bob that copies you goes under "Maya, Bob". |
| Sender and Reply-To differ | Grouped by sender (From); the reply still goes to Reply-To. |
| One person uses several addresses | Not merged in 1.0; each address has its own row. |
| Suspicious or spoofed mail | No extra handling in 1.0; it relies on the mail provider's spam filtering. |

## 3. What 1.0 delivers

| What the user wants to do | What the first release should provide |
|---|---|
| Install and get started | The Windows version comes as a code-signed installer on GitHub Releases, and can also be installed and upgraded with winget, with no account or activation code. The first experience uses Maya's message from section 1: users answer the meeting time and the pilot discount separately and see how both decisions are written into one draft. |
| Connect their own mailbox | Several accounts signed in at once, incremental sync (90 days the first time), local cache and search, HTML reading, attachments, rich text composing, draft sync, and sending. Windows 1.0 supports Gmail accounts that can create app passwords, and personal Outlook.com and company Microsoft 365 mailboxes connected through Microsoft Graph. |
| Write, send, and receive | Write new messages, reply, and forward inside the app. Each account can have a signature (AI drafts do not generate a second one). Accounts with aliases can choose the sending address. New mail shows a Windows system notification. After the window is closed, the app minimizes to the tray and keeps receiving mail, with optional start at sign-in. Version 1.0 has no undo send. |
| See their schedule | The Calendar entry shows the primary Google calendar through the Google Calendar API and the calendars of Outlook.com / Microsoft 365 accounts through Graph. When AI analyzes a message, it finds the events in it: Outlook accounts write them to the account's calendar in one click (`Calendars.ReadWrite`), and Gmail accounts generate an `.ics` file for the system calendar app to import. Handling meeting invitations and checking free time are left for later versions. |
| Connect AI | The settings page supports adding and saving several CLI connections at once. Each shows the tool name, chosen model, availability, where processing happens (on the computer or in the cloud), and whether background analysis is supported. Users can set a default connection and later switch among saved ones. Tools that need sign-in use their own official authorization flow. A direct connection with an API key is offered as another option for users to choose. |
| Handle everyday correspondence | Browse by person, headers for each message, replies within a topic, directions below each message, editable drafts, and sending confirmed by the user. Chinese summaries and translations are available on demand, intent can be added in Chinese, and back-translations can be expanded. |

**Connecting Gmail for the first time.** The desktop app supports using your own Google Desktop app OAuth client to authorize the mailbox and the read-only primary calendar in one step. When using an app password for mail, users turn on 2-Step Verification in their Google account, manually create an app password for LetterCue, and enter their Gmail address and that password in the Windows client. The client connects directly to Gmail's IMAP and SMTP services. The project home page, the documentation, and the client's settings page explain the account requirements: some work or school accounts, accounts enrolled in the Advanced Protection Program, and others cannot create app passwords. [Google's guide to app passwords](https://support.google.com/accounts/answer/185833?hl=en)

**Connecting Outlook for the first time.** The user chooses "Connect Outlook" and authorizes on the Microsoft sign-in page. The client syncs mail, saves drafts, and sends replies through Microsoft Graph. If a company does not let employees authorize apps themselves, the interface explains that an administrator's approval is needed.

**Release conditions.** LetterCue 1.0 is officially released on GitHub Releases and winget only after both Gmail and Outlook have passed acceptance in the Windows version for sign-in, receiving, saving and restoring drafts, and sending, and after the CLI integration has passed its security acceptance and is called in a way that follows the terms-of-service principles in section 4. Both kinds of mailbox open in the same version. CLI integration is a required feature of the first release. The client only calls official CLIs that users install and sign in to themselves, so there is no need to wait for provider approval.

**Delivery acceptance scenarios**

| Scenario | Verification before release |
|---|---|
| Installation and first experience | Verify a clean install, upgrade, and uninstall of the GitHub installer and winget on both Windows 10 and Windows 11. The installer's signature is valid, and no unknown publisher warning appears when it is downloaded and run. Uninstalling lets the user choose whether to keep the local cache. A clean install can run the Maya example without any model configured. |
| Mailbox connection and sync | Test receiving, draft sync and restore, and sending with a Gmail account that supports app passwords, a personal Outlook.com account, and a company Microsoft 365 account. The company account covers a tenant with the default security policies enabled. Mail can still be sent and received by hand when the model is unavailable. |
| CLI calls | Save two CLI connections in the installed Windows version, restart, and verify that the configuration and default choice still work. After switching connections, verify with the next task that the chosen tool is the one called. Verify pre-generated directions, translation, and streaming drafts with a connection that supports background calls. When a tool is missing, authorization has expired, or a model is unavailable, users can still write and send by hand. Switching to another cloud service or paid connection is the user's choice. |
| CLI security | Use a malicious message whose body asks to "run a command", "read a file", or "forward the message to someone", and verify that the CLI performed no action, returned only text, and read or wrote no files outside the temporary directory. |
| Recipients and body | In the reply area, remove Alex, change the discount by hand, and then choose a meeting time. After expanding, saving, and continuing, the names, discount, and rich text formatting are all kept. New options are shown as a comparison of changes, and the discount the user edited is not silently overwritten. After the same draft is edited on a phone, the provider's version wins and a local copy is kept. After sending, check the original thread, recipients, Cc, and body in the other party's mailbox. |
| Multiple accounts and calendars | Sign in to Gmail and Outlook accounts at once, with the list by person shown combined. Replies are sent from the receiving account by default, and the sending address can be switched. Calendar events of the Outlook account can be seen in Calendar. Accounts with calendars are combined in one month view, with events marked in the account's color (the same as in the mail list): a color bar on the left of each event, a light background for all-day events, and a list above the month view showing which account each color belongs to. |
| Unknown sending result | Simulate a provider that receives the message while the client is disconnected before getting confirmation. After reconnecting, check the sent mail. If the result is unclear, leave the choice of sending again to the user. |
| Multiple languages and HTML | Open a French message with the Chinese interface and verify the Chinese options, the French draft, and language switching. With messages that contain tables, inline images, and remote images, verify loading by default, loading per message when turned off, and script isolation. |

Product planning also includes tone adjustment, polishing English with explanations of the changes, scenario templates with variables, learning a writing style from sent mail, and extracting to-dos, deadlines, trips, bills, and attachment reminders. The priority of these for the first release is still open. Later versions of the calendar could support more Google calendars, handle meeting invitations, write events from messages to Google Calendar (Outlook can already be written directly, and other accounts export `.ics`), and take free time into account when replying.

## 4. Mail, models, and costs

The client connects directly to mail providers. Gmail uses IMAP for sync and SMTP for sending. Personal Outlook.com and company Microsoft 365 use Microsoft Graph to send, receive, and sync drafts. Gmail app passwords, Outlook tokens, and keys that users enter for direct API connections are stored in Windows Credential Manager. The desktop app keeps the mail cache on the computer (`%LOCALAPPDATA%`). The cache itself is not additionally encrypted and relies on Windows account permissions and disk encryption such as BitLocker. When a cloud model is enabled, the settings page explains which mail content is sent to the chosen model provider. When "Local only" is chosen, a model on the computer does the processing. If the model is unavailable, replies can still be written by hand.

**The CLI is the main way of calling AI.** Each task uses one chosen connection that fits the privacy settings of that message. If the chosen connection is unavailable, the user chooses another available one. The client passes the mail content needed for the task to the selected tool and shows the returned directions, translation, or draft in the original conversation. Ollama is also integrated as a CLI: the client calls the `ollama` command line, which can use models already downloaded to the computer or, after sign-in, Ollama Cloud models.

**Terms-of-service principles.** Technically, the client can call the CLIs on the user's computer directly. Whether this complies depends on how the CLI is signed in. Signed in with an API key, it is billed by usage and complies with the provider's terms. Signed in with a subscription plan such as Pro or Max, Anthropic's terms state that third-party apps are not allowed to "send requests on behalf of users with subscription credentials"; plan limits are designed for "ordinary individual use", and restrictions may be applied without notice ([Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)). Therefore:

1. Only call official CLIs exactly as the user installed them, with all sign-in going through the official flow. The client does not read, store, or pass on any sign-in token or session credential.
2. When adding a CLI connection, the user states the sign-in method (API key or subscription plan). If it is not stated, it is treated as a subscription plan. The settings page explains that use of a subscription plan is subject to the provider's terms, that automatic analysis may go beyond ordinary individual use, and that users judge the risk for themselves.
3. For connections signed in with a subscription plan, the first prompt defaults to "Do not turn on automatic analysis", and calls are made only when the user opens a message or clicks a direction.
4. The corresponding rules for Codex (OpenAI) will be added after reading its official documentation. For full certainty, Anthropic and OpenAI can be asked.

**CLI security restrictions (mandatory).** Message bodies are untrusted content, while Claude Code, Codex, and similar tools are agents that can run commands and read and write files. Every call must turn off all tools with the CLI's own parameters; run in an empty temporary directory that is newly created each time and deleted afterwards; load no MCP servers, plugins, or user configuration; and accept only structured text output in the agreed format, discarding anything that does not conform. If a CLI, or one of its modes, cannot meet these restrictions, that connection is not offered.

When automatic analysis is on, a model within the chosen connection that suits triage first judges whether a reply is needed. For example, a group message that asks each person to confirm attendance should also get reply options, while pure notifications such as verification codes and receipts can be skipped. Users can turn automatic analysis off, or set rules by contact or folder, such as using only local models. The message body is treated as content to process, and the model only produces text. Sending and forwarding are done by the client on the user's action.

**Costs.** LetterCue is free, and later versions will be too. Cloud calls are metered by the authorization method of the chosen CLI or the API key entered, and users settle directly with the model provider. With a local model, inference runs on the user's device.

## 5. Open source and release

**License.** The code is released under GPL-3.0-or-later: anyone may use, modify, and redistribute it, and distributing a modified version requires publishing the source under the same license. GPL-3.0 is compatible with the MIT and Apache-2.0 dependencies common in the Rust ecosystem. CI uses `cargo-deny` to check dependency licenses, rejects licenses incompatible with GPL-3.0 (such as GPL-2.0-only and proprietary licenses), and checks for known security vulnerabilities.

**Distribution.** Every version provides a Windows installer and checksums on GitHub Releases and submits a manifest to the official winget repository, so users can install and upgrade with winget. GitHub Actions handles building, signing, uploading, and updating the winget manifest.

- **Code signing**: an unsigned installer triggers a Windows SmartScreen warning. The plan is to apply for a free signing service for open-source projects (such as SignPath Foundation), and to consider buying a certificate if that is not approved. Official releases must be signed.
- **Runtime environment**: the interface is drawn by Dioxus Native (Blitz) itself and does not depend on system components such as WebView2 (since 2026-12-10; the earlier Dioxus Desktop version needed WebView2).
- **Updates**: every merge to main automatically publishes a version. The client checks GitHub Releases for new versions in the background, downloads them, verifies the checksum, and then prompts for a restart to update. If the app is not restarted, the update is installed on exit or at the next start. Automatic updates can be turned off in the tray menu. winget users can also update with `winget upgrade`.

**Mailbox credentials and open source.** Outlook uses a public client with PKCE sign-in. The client ID is public with the source, and no client secret is needed. Company tenants may require publisher verification, and the Microsoft partner account this needs has to be evaluated. Gmail can use an app password, or import the user's own desktop OAuth client and authorize in the browser. Publishing a Google OAuth client owned by the project to the public requires passing Google's restricted scope review for full Gmail access.

**Privacy.** The client collects no telemetry by default. Logs and crash reports contain no message bodies, addresses, or credentials. When reporting a problem, users can preview and edit the diagnostic information to be attached.

**Collaboration.** The repository provides:

| File | Contents |
|---|---|
| `CONTRIBUTING.md` | How to build, code conventions, and the commit and PR process |
| `SECURITY.md` | How to report vulnerabilities privately through GitHub security advisories instead of disclosing them in public issues |
| `CODE_OF_CONDUCT.md` | Code of conduct |
| Issue and PR templates | Ask for the system version, mailbox type, AI connection type, and redacted logs |
| `CLA.md` | Full text of the contributor license agreement and how to sign it |

**Contributor license agreement (CLA).** External contributors sign the CLA before their first PR is merged. It grants the project maintainers the right to use and relicense the contribution, and confirms that the contribution is the contributor's own work or that they have the right to submit it. This way, if the project later adjusts its license (for example by adding another licensing option), it does not need to ask every contributor for consent.

- **Signing process**: a CLA bot on GitHub (such as CLA Assistant or a similar GitHub Action) checks automatically. Contributors sign once by commenting in the PR or clicking a link. Signatures are recorded in the repository or the service, and a PR without a signature cannot be merged.
- **Agreement text**: adapted from an established template (such as the Apache individual contributor agreement or Harmony Agreements), and reviewed by a legal professional before it takes effect.
- **Addressing concerns**: the CLA and `CONTRIBUTING.md` state the project's commitment that contributions received under the CLA will always be released under GPL-3.0-or-later or another OSI-approved open-source license.
- **Scope**: the CLA applies only to external contributors; the maintainer's own commits do not need to be signed.

**CI.** Every PR runs `cargo fmt`, `clippy`, the tests, and `cargo-deny`. Version 1.0 officially supports only Windows, but CI also compiles on Windows, macOS, and Linux so that contributors on other platforms can take part. IMAP / SMTP integration tests use a local mail server in a container and do not depend on real accounts. Tests with real Gmail and Outlook accounts run only in a private environment, and credentials are never exposed to external PRs.

**Making the repository public now.** The planning documents also welcome feedback from the community. Before going public, confirm that the commit history contains no keys or tokens, that the avatars and concept images in `docs/images/` may be published, and that the name LetterCue does not clash with an existing project or trademark (if it does, rename before promoting it).

**Ongoing maintenance.** The project can open sponsorship channels such as GitHub Sponsors. The roadmap and open items are public in GitHub Issues or Discussions.

## 6. Order of work and open items

**Step one: AI command-line prototype.** Before any interface, build a command-line tool that reads a sample message (`.eml`), extracts questions and options through a CLI connection (Claude Code, Codex, Ollama), generates a draft from the user's choices, and supports "rewriting the whole message from the current draft + showing a comparison of changes". This step also:

- implements CLI calls according to the terms-of-service principles in section 4, and adds the explanation of Codex's terms;
- puts the CLI security restrictions in place and verifies them with a malicious sample message;
- settles the structured format of AI output (questions, source sentence locations, options, answer later);
- builds a set of sample messages with multiple languages, multiple questions, Cc, and forwards as a regression corpus.

**Implementation progress.** The status of each milestone, unfinished items, and next steps are in ["Implementation progress" in the development guide](DEVELOPMENT.md#implementation-progress-handoff-notes), which is updated at the end of every round of work.

**Current order of implementation (2026-12-01).** Outlook and Gmail sync in M2 already uses SQLite, and the desktop app and command line share mailboxes. M3 has local autosave and manual sync from the desktop. With both mock services, it has been verified that a reply can be restored from another device, that a conflicting local copy is kept, and that provider drafts are cleaned up after sending. Appending to Gmail and cleaning up the old version are done in two steps, and after an interruption they are checked by the recorded Message-ID and UID. The desktop app supports connecting Gmail or Outlook, choosing a separate cache directory, switching accounts, and restoring after a restart. Mail can be browsed by account, or combined by person across accounts in "All mailboxes". The timeline keeps the source of every message, so the original message can be selected and answered from the mailbox that received it. Each account's local and provider drafts are kept separately. By default the window syncs all accounts every five minutes (counted from the end of the last sync), and postpones this while a reply is being edited. The switcher at the top of the mail column chooses which accounts are shown (several can be selected, `Ctrl+0`…`Ctrl+9`). The choice is saved in the account list, and hidden accounts keep syncing and notifying. Each account can have a short name and a color. The list by person in M2 shows the number of unread messages in the cached inbox, and a single original message can be marked as read in the timeline, which is written back to its Gmail or Outlook account. The left column supports full-text search of the local cache (including "All mailboxes"), and clicking a result expands that message in the conversation timeline. New messages can be written from "Compose", messages can be forwarded in the timeline (with the original attachments), `mailto:` links in messages open a prefilled new message in the app, and unsent new messages are saved on the computer and can be found again. Drafts of new messages and forwards also sync with the provider's drafts folder and can be continued on another device. Older messages can be searched on the server from below the search results, and the results are downloaded into the local cache. Signatures can be set per account. The sending alias of the current account can be switched at the top of a draft, and the choice is kept during sync and sending. The "Archive", "Junk", and "Deleted" folder area at the bottom of the left column is complete: the original messages can be viewed and moved back to the inbox, and local search includes archived mail. M4 has the Outlook calendar (read-only, viewed by month, with this month and next month cached), system notifications for new mail, and the tray and start at sign-in on Windows. M5 has a per-user Inno Setup installer (which installs WebView2 if missing and can optionally delete local data on uninstall), and GitHub Actions workflows for building, smoke testing, creating a draft Release, and submitting the manifest to winget. Notifications from the installed version are shown as LetterCue. Code signing is integrated with SignPath and awaiting approval; unsigned versions are not submitted to winget. Next steps: apply for code signing, run the release workflow on GitHub, and verify installation on Windows 10; then acceptance with real accounts, including cross-client drafts, alias delivery, the folder area, and calendar authorization for Gmail, personal Outlook.com, and Microsoft 365, and checks of the tray menu and start at sign-in on a real machine.

**Overall milestones.** Dioxus interface prototype (rich text editor written in Rust, HTML mail isolation) → receiving and browsing by person → sending and draft sync → multiple accounts, calendar, signatures, notifications, and tray → signed installer and release.

**Spell checking (decided 2026-12-09).** The composer in the WebView version uses the spell checker built into WebView2. After the migration to Dioxus Native (see [docs/dioxus-native-migration.md](dioxus-native-migration.md)), the Native version does not offer spell checking for now and does not integrate Windows' `ISpellChecker`. This will be reconsidered based on user feedback.

**Open items.**

- The CLA text (needs legal review before it takes effect).
- The result of the code signing application (the release workflow already has a SignPath signing step).
- The first-release priority of tone adjustment, polishing, templates, style learning, information extraction, and similar features.

## Appendix · Implementation reference and concept images

<details>
<summary>Draft technical design</summary>

| Module | Design and candidate dependencies |
|---|---|
| Desktop and domain model | Use a Rust Cargo workspace as far as possible. The Windows desktop interface uses Dioxus Desktop and shows HTML mail through the system WebView. HTML mail is placed in an iframe with the `sandbox` attribute and no same-origin access, combined with a strict CSP, to isolate it from the app's interfaces. The rich text composer is written in Rust in Dioxus (based on contenteditable) without a JS editor, and needs a prototype first. `mail-core` defines Account, Conversation (correspondence shown by person), Thread (standard mail thread), Message, and Draft. |
| Mail transfer and storage | The Gmail side uses tokio, async-imap, mail-parser, and lettre to sync, parse, and send mail. The Outlook side syncs incrementally by folder through Graph and shows received mail, sent mail, and drafts in one conversation. A reply creates a reply-all draft, saves the names and body the user edited, and then sends it. `mail-store` uses rusqlite with SQLite built into the program, sharing write transactions committed per folder with the existing sync interface. Full-text search uses an SQLite FTS5 trigram index in the same database, updated in the same transaction as the messages so it can never be inconsistent with the cache. Both Chinese and English are matched by substring, so no Chinese tokenizer is needed, and words shorter than three characters are compared one by one. |
| Identity and grouping | `conversation` links parent messages by In-Reply-To / References and recognizes forwards by combining the subject and markers in the body. It handles aliases, multiple addresses, and provider address rules. Original headers are kept during sync, and correct thread references are written when sending. Stripping quotes and signatures uses rules first, with AI when necessary. |
| Models and extensions | `ai` primarily starts the chosen executable through a CLI adapter, passes the message as input data, and reads streaming results. Automatic tasks enable only text inference. CLI adapters cover Claude Code, Codex, and Ollama, and calls follow the security restrictions in section 4. An optional API adapter calls Anthropic or OpenAI-compatible services over HTTP and returns results through the same interface. Drafts are updated by "current draft + new options → rewrite the whole draft → generate a comparison of changes", without maintaining a mapping between paragraphs and questions. Tasks include triage, extracting questions, drafting, expanding intent, rewriting, translation, and structured extraction. `extract` can use JSON Schema, and `templates` can use minijinja. |
| Mailbox authentication | `mail-auth` connects to IMAP / SMTP over TLS with the Gmail address and app password. If the password is revoked, it guides the user to generate a new one in the Google account and update the credential. Outlook signs in through Microsoft OAuth, calls Graph with the current user's delegated permissions, and requests permission to read, write, and send mail and for offline access. |
| Other browsing details | Mailing lists, notifications, and noreply messages stay in the list by person without their own section. Automatic analysis still skips pure notifications. Large groups can be shown in a group style. The number of avatars per row, collapsing of long name lists, and the threshold for large groups can be adjusted as the interface is validated. |

</details>

<details>
<summary>Early interface explorations (4 images)</summary>

These four images record the design discussion. The current Cc style and reply entry are in the two images in the main text. The folder navigation, separate generate button, and permanent back-translation in the early drafts are kept only for reference. The Files entry on the left of the images in the main text is not part of 1.0.

![Conversation view exploration: the same participants discussing several topics](images/people.png)

![Reading exploration: an English message with a Chinese summary](images/inbox.png)

![Decision exploration: the meeting and discount questions in one message](images/decisions.png)

![Checking exploration: an English draft with an optional Chinese back-translation](images/review.png)

</details>
