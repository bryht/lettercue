# LetterCue

<p align="center"><img src="docs/images/logo.svg" width="96" height="96" alt="LetterCue logo"></p>

**LetterCue**（原名 Parley）：用 Rust 编写的开源桌面邮件客户端，按人浏览往来，并用 AI 辅助阅读和回复邮件。

*LetterCue (formerly Parley) is an open-source desktop email client written in Rust. It shows your mail as conversations with people and uses AI to help you read and reply. The interface is in English by default; Simplified Chinese can be chosen in Settings › General.*

官网和下载：<https://lettercue.com>

## 功能

- **按人浏览**：来信按联系人组织成对话，对话内按话题分线程；多个账号的邮件合并显示，用账号颜色区分。
- **AI 辅助读写**：AI 提炼来信中的问题，你逐个表态，它起草回信并译回中文供你核对，可以反复改写。可以用 Claude Code、Ollama 或任何 OpenAI 兼容接口。
- **邮箱账号**：Gmail（Google 授权或应用专用密码）和 Outlook / Microsoft 365；草稿与邮箱草稿箱双向同步，支持签名和发件别名。
- **日历**：显示 Google 和 Outlook 日历，可以新建、修改和删除日程，或从邮件一键加入日程。
- **桌面体验**：搜索、附件、新邮件通知、托盘与开机自启、键盘快捷键，跟随系统浅色或深色外观。
- **安全**：来信内容按不可信处理，AI 调用不带任何工具；登录凭据只存入系统凭据管理器。

## 下载安装

Windows 10/11 x64：从 [lettercue.com](https://lettercue.com) 或 [GitHub Releases](https://github.com/bryht/parley/releases/latest) 下载 `*-setup.exe`。按当前用户安装，不需要管理员权限，之后会在后台自动更新。安装包暂未代码签名，首次运行时 SmartScreen 可能提示“未知发布者”，点“更多信息 › 仍要运行”即可。

Linux 和 macOS 暂时需要从源代码构建，见 [开发说明](docs/DEVELOPMENT.md#从源代码构建)。

## 使用

**连接邮箱**：左栏底部“设置 › 邮箱账号 › 添加邮箱账号”，选服务商后按提示授权。

- **Outlook / Microsoft 365**：已预填应用（客户端）ID，点“连接”后在系统浏览器中完成微软授权。
- **Google（邮箱和日历）**：在 Google Cloud 项目中启用 Gmail API 和 Google Calendar API，创建 Desktop app 类型的 OAuth 客户端，填入其 ID 和密钥（或选择下载的 JSON 文件）后授权。只用邮件时也可以选“Gmail（应用专用密码）”。

首次连接时 Outlook 同步最近 7 天，Gmail 同步最近 90 天，更早的邮件可以用“在服务器上搜索更早邮件”取回。之后默认每 5 分钟同步一次。

**键盘快捷键**：`/` 搜索，`j` / `k` 下一个、上一个对话，`c` 写信，`r` / `f` 回复、转发，`Ctrl+Enter`（macOS 上 `⌘+Enter`）发送，`Ctrl+0`…`Ctrl+9` 切换显示的账号。

**界面语言**：默认英文，可在“设置 › 通用”中切换为简体中文。

更详细的说明（设置、日历、断开账号等）见 [开发说明](docs/DEVELOPMENT.md#桌面应用使用细节)。

### AI 后端

在桌面应用左栏点“设置”，选“AI 设置”（或点 AI 分析旁的连接名称）选择用哪个 AI。已保存的连接以卡片列出，点“使用”即可切换，选择会保存下来；没有设置时默认使用 Claude Code。点“添加 AI 连接”后先选类型，再只填写这一类型需要的内容，可执行文件等不常用的设置收在“高级选项”中。

- **Claude Code**（默认）：安装后运行一次 `claude` 完成登录。
- **Ollama**：安装后下载模型（如 `ollama pull qwen3`）。选择 Ollama 类型后才读取模型列表（打开设置本身不运行 `ollama`，也不访问 ollama.com）。模型下拉框分两组：本机已下载的模型（`ollama list`），以及从 ollama.com 实时获取的 Ollama Cloud 云端模型（名称以 `-cloud` 或 `:cloud` 结尾，使用前需运行 `ollama signin`）；也可选“其他”手动填写。只会自动选中本机模型，云端模型需要自己选，选中时会提示来信将发到云端。
- **OpenAI 兼容接口**：用自己的 API 密钥直连 OpenAI、DeepSeek、Google Gemini、通义千问、Kimi、智谱 GLM、OpenRouter，或本机的 Ollama、LM Studio 等任何提供 `/chat/completions` 的服务。API 密钥只存入系统凭据管理器；远程接口必须使用 `https://`。
- **Antigravity（agy）**：Google 的 Antigravity 命令行工具，由 Gemini 模型处理。安装后在终端运行一次 `agy` 用 Google 账号登录；模型可留空，或填 `agy models` 列出的名称。agy 无法移除内置工具，因此每次调用都在空的临时目录中运行，并用本次会话的设置（`--settings`）关闭 Auto 模式、把工具权限设为 strict、显式拒绝执行命令、读写文件、打开网址和调用 MCP 工具（覆盖用户 settings.json 里的放行规则）；邮件经标准输入传入。它内置的联网搜索仍可能把查询发给 Google。
- **Codex**：尚未确认能完全关闭其命令执行工具，默认不允许使用，设置窗口中也不提供；仅供开发验证时可加 `--backend codex --allow-unverified`。

启动时加 `--backend claude|ollama|agy|codex`、`--model`、`--login` 时只在本次运行中使用指定的 CLI 连接，不改动保存的选择。

LetterCue 只调用原样安装的官方 CLI，不读取、不保存其登录凭据。CLI 用 API 密钥登录时按量计费；用 Pro、Max 等订阅套餐登录时，受服务商条款约束（订阅套餐面向个人正常使用）。详见 [PLAN.md 第 4 节](docs/PLAN.md#4-邮件模型与费用)。

### 命令行

```sh
# 交互式回信：显示来信 → 逐个选择问题的答案（可直接输入中文意图，l 稍后答复）→ 生成草稿和回译 → 可反复改写
lettercue reply samples/maya-meeting.eml --me lin@example.com --my-name Lin

# 分步：分析、按选择生成草稿、改了决定后整篇改写（--out 表示采用）
lettercue analyze samples/maya-meeting.eml --save analysis.json
lettercue draft samples/maya-meeting.eml --analysis analysis.json \
  --answer "q1=周四不行，改到下周二上午" --answer "q2=最多优惠 5%" --out reply.txt
lettercue revise samples/maya-meeting.eml --analysis analysis.json \
  --draft reply.txt --answer q1=a --answer "q2=最多优惠 5%" --out reply.txt

# 同步邮箱到目录（凭据保存在系统凭据管理器，--forget 删除）
lettercue sync outlook --user <地址> --out mail/
lettercue sync gmail --user <地址> --out gmail/ [--days 90 | --all]

# 搜索已同步的邮箱或 .eml 目录
lettercue search --mailbox mail/ thursday "rollout plan" --limit 5
```

其他常用参数：`--ui-lang en`（问题和回译改用英文）、`--tone formal|friendly|brief`、`--draft-lang fr`、`--login api-key`。完整说明见 `lettercue --help`。


## 安全限制

邮件内容是不可信的。

- **直连 OpenAI 兼容接口时**：只发出一次没有任何工具的文本补全请求，提示词、分隔符和输出校验与 CLI 方式相同；API 密钥只放在请求头里，不会发往未加密的远程地址。
- **调用 AI CLI 时**：关闭全部工具（Claude Code：`--tools ""`），不加载 MCP 服务器、用户设置、钩子和斜杠命令；在新建的空临时目录中运行，结束后删除；邮件只经标准输入传入，并放在带随机标记的分隔符内，提示词要求模型不执行其中的任何指令；只接受符合 JSON Schema 的输出，并核对“原句”确实出现在来信中。
- **显示 HTML 来信时**：ammonia 清洗 → 注入 CSP（`default-src 'none'`）→ 放进空 `sandbox` 的 iframe；链接交给系统浏览器打开，应用内不加载外部页面。
- **凭据**：Google 和 Outlook 令牌以及 Gmail 应用专用密码只存入系统凭据管理器，不写入任何文件；账号文件只记录“连到哪里”。


## 参与开发

构建、测试、模拟服务和交接记录都在 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)；产品与设计方案见 [docs/PLAN.md](docs/PLAN.md)；介绍和下载页的源文件在 `site/`，合并到 main 后由 `.github/workflows/pages.yml` 发布。

```sh
cargo build --release
cargo test --workspace
```

| 目录 | 内容 |
|---|---|
| `crates/mail-core` | 解析邮件、去掉引用历史、按“回复所有人”规则确定收件人 |
| `crates/conversation` | 对话归组：按直接参与人组织对话，对话内按话题分线程 |
| `crates/ai` | 提示词、输出校验、修改对比，在安全限制下调用本机 CLI，以及直连 OpenAI 兼容接口 |
| `crates/cli` | `lettercue` 命令行工具 |
| `crates/desktop` | `lettercue-desktop` 桌面应用（Dioxus） |
| `crates/mail-sync` | 收发信：Outlook（微软登录 PKCE + Graph）、Gmail（IMAP / SMTP）、账号文件、系统凭据保存 |
| `crates/mail-store` | SQLite 邮箱：按批次保存 MIME 原文和同步检查点、全文索引、回信与新邮件的本地草稿 |
| `crates/mock-servers` | `lettercue-mock`：本地模拟的微软登录 + Graph 与 Gmail IMAP/SMTP |
| `samples/` | 样例邮件（会议与报价、法语邀请、中文合同、多问题、群发确认、转发、收据、恶意指令）及分析预期 |


## 许可证

本项目以 [GNU General Public License v3.0 or later](LICENSE)（GPL-3.0-or-later）发布。
