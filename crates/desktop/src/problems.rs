//! 把界面看不到的错误记到配置目录的 `problems.log`：Windows 上程序没有控制台，`eprintln!`
//! 的内容和崩溃信息都会丢失。文件超过 256 KiB 时先清空。
use std::io::Write;

const FILE: &str = "problems.log";
const MAX_BYTES: u64 = 256 * 1024;

/// 追加一行带时间的记录，同时照常写到标准错误。
pub fn record(message: &str) {
    eprintln!("{message}");
    let Some(dir) = crate::settings::config_dir() else {
        return;
    };
    let path = dir.join(FILE);
    let too_big = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(!too_big)
        .write(true)
        .truncate(too_big)
        .open(&path);
    if let Ok(mut file) = file {
        let now = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "[{now}] {} {message}", mail_core::APP_NAME);
    }
}

/// 崩溃时把原因和调用栈记下来，之后照常交给默认处理。
pub fn record_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        record(&format!("panic: {info}\n{backtrace}"));
        default(info);
    }));
}
