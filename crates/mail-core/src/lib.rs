//! LetterCue 的邮件领域模型。
//!
//! 第一阶段只覆盖 AI 原型需要的部分：解析一封 `.eml`、提取正文、
//! 按“默认回复所有人”的规则确定收件人。

/// 产品名称，界面、窗口标题、通知和 AI 提示中显示。
pub const APP_NAME: &str = "LetterCue";

/// 这个版本对应的 PR 编号：发布流程构建时设置环境变量 `LETTERCUE_PR`，本地构建为空。
pub const BUILD_PR: Option<&str> = option_env!("LETTERCUE_PR");

/// 显示给用户的版本号，带上 PR 编号，例如 `0.1.300 (#89)`；没有 PR 编号时只有版本号。
pub fn version_label() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match BUILD_PR.map(str::trim).filter(|pr| !pr.is_empty()) {
        Some(pr) => format!("{version} (#{pr})"),
        None => version.to_owned(),
    }
}

mod address;
mod body;
pub mod i18n;
pub mod inline;
mod message;

pub use address::Mailbox;
pub use body::{has_quoted, strip_quoted};
pub use inline::InlineImage;
pub use message::{Attachment, Email, ParseError, ReplyRecipients};
