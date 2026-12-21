//! 从改名前的版本（Parley，以及更早的 Letterdesk）迁移本机数据。每次启动时最先运行，已迁移或没有旧数据时什么也不做：
//!
//! - 配置目录（账号清单、设置）和数据目录（默认位置的邮件缓存、下载的更新）改名为 `LetterCue`；
//! - 账号清单中指向旧数据目录的缓存路径改到新位置。
//!
//! 邮箱数据库文件（`mail_store`）和系统凭据管理器中的登录凭据（`mail_sync::credentials`）
//! 在第一次读取时各自迁移，用户自己指定的缓存目录也因此照常可用。
use std::path::{Path, PathBuf};

/// 改名前的目录名，较新的在前：同时存在时只迁移第一个。
const LEGACY_DIRS: [&str; 2] = ["Parley", "Letterdesk"];
/// 现在的目录名，与 `settings::config_dir` 等处相同。
const DIR: &str = "LetterCue";

pub fn run() {
    // 开发和验收脚本用环境变量指定配置目录，不碰系统目录。
    if std::env::var_os("LETTERCUE_CONFIG_DIR").is_some() {
        return;
    }
    // macOS 上两者是同一个目录，第二次时旧目录已不存在。
    for base in [dirs::config_dir(), dirs::data_local_dir()]
        .into_iter()
        .flatten()
    {
        if let Err(e) = rename_dir(&base) {
            eprintln!(
                "{}",
                t!(
                    "无法迁移 {} 中的旧数据：{e}",
                    "Could not migrate old data in {}: {e}",
                    base.display()
                )
            );
        }
    }
    if let Some(base) = dirs::data_local_dir() {
        for legacy in LEGACY_DIRS {
            if let Err(e) = crate::accounts::Accounts::relocate(&base.join(legacy), &base.join(DIR))
            {
                eprintln!(
                    "{}",
                    t!(
                        "无法更新账号的缓存目录：{e}",
                        "Could not update the accounts' cache folders: {e}"
                    )
                );
            }
        }
    }
}

/// 把 `base` 下的旧目录（按 `LEGACY_DIRS` 的顺序找第一个）改名为新目录。新目录已存在时不动，返回是否改了名。
fn rename_dir(base: &Path) -> std::io::Result<bool> {
    let new: PathBuf = base.join(DIR);
    if new.try_exists()? {
        return Ok(false);
    }
    let Some(old) = LEGACY_DIRS
        .iter()
        .map(|d| base.join(d))
        .find(|d| d.is_dir())
    else {
        return Ok(false);
    };
    std::fs::rename(&old, &new)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_each_old_folder_once() {
        for legacy in LEGACY_DIRS {
            let base = tempfile::tempdir().unwrap();
            let old = base.path().join(legacy);
            std::fs::create_dir_all(old.join("mailboxes/gmail-a")).unwrap();
            std::fs::write(old.join("settings.json"), b"{}").unwrap();
            assert!(rename_dir(base.path()).unwrap());
            let new = base.path().join(DIR);
            assert!(!old.exists());
            assert!(new.join("settings.json").is_file());
            assert!(new.join("mailboxes/gmail-a").is_dir());
            // 再运行一次不做任何事。
            assert!(!rename_dir(base.path()).unwrap());
        }
    }

    #[test]
    fn prefers_the_newer_old_name() {
        let base = tempfile::tempdir().unwrap();
        for dir in LEGACY_DIRS {
            std::fs::create_dir_all(base.path().join(dir)).unwrap();
        }
        assert!(rename_dir(base.path()).unwrap());
        assert!(!base.path().join("Parley").exists());
        assert!(base.path().join("Letterdesk").is_dir());
    }

    #[test]
    fn keeps_both_folders_when_the_new_one_exists() {
        let base = tempfile::tempdir().unwrap();
        for dir in [LEGACY_DIRS[0], DIR] {
            std::fs::create_dir_all(base.path().join(dir)).unwrap();
        }
        assert!(!rename_dir(base.path()).unwrap());
        assert!(base.path().join(LEGACY_DIRS[0]).is_dir());
        // 都没有时也不报错。
        assert!(!rename_dir(&base.path().join("none")).unwrap());
    }
}
