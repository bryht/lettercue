//! Windows：把图标和版本信息嵌入 lettercue-desktop.exe（资源管理器、任务栏和 SmartScreen 显示）。

fn main() {
    println!("cargo:rerun-if-changed=assets/lettercue.ico");
    println!("cargo:rerun-if-env-changed=LETTERCUE_PR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    // 产品版本带上 PR 编号（发布流程设置 LETTERCUE_PR），文件版本保持纯数字。
    let product_version = match std::env::var("LETTERCUE_PR")
        .ok()
        .filter(|pr| !pr.trim().is_empty())
    {
        Some(pr) => format!("{version} (#{})", pr.trim()),
        None => version.clone(),
    };
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/lettercue.ico")
        .set("ProductName", "LetterCue")
        .set("FileDescription", "LetterCue")
        .set("CompanyName", "LetterCue contributors")
        .set("LegalCopyright", "GPL-3.0-or-later")
        .set("OriginalFilename", "lettercue-desktop.exe")
        .set("ProductVersion", &product_version)
        .set("FileVersion", &version);
    if let Err(e) = resource.compile() {
        panic!("无法嵌入 Windows 资源（需要 Windows SDK 的 rc.exe）：{e}");
    }
}
