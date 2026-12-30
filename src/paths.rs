use std::path::PathBuf;

/// 应用数据目录（跨平台）：
/// macOS: ~/Library/Application Support/VouchLens
/// Windows: %APPDATA%\VouchLens
/// Linux: $XDG_DATA_HOME/VouchLens 或 ~/.local/share/VouchLens
pub fn support_dir() -> PathBuf {
    if let Ok(p) = std::env::var("VOUCHLENS_SUPPORT_DIR") {
        if !p.is_empty() { return PathBuf::from(p); }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(h) = home_dir() { return h.join("Library/Application Support/VouchLens"); }
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() { return PathBuf::from(appdata).join("VouchLens"); }
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() { return PathBuf::from(xdg).join("VouchLens"); }
    }
    home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".local/share/VouchLens")
}

pub fn logs_dir() -> PathBuf {
    if let Ok(p) = std::env::var("VOUCHLENS_LOG_DIR") {
        if !p.is_empty() { return PathBuf::from(p); }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(h) = home_dir() { return h.join("Library/Logs/VouchLens"); }
    }
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.is_empty() { return PathBuf::from(local).join("VouchLens/logs"); }
        }
    }
    support_dir().join("logs")
}

pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(p) = std::env::var("USERPROFILE") { if !p.is_empty() { return Some(PathBuf::from(p)); } }
    }
    std::env::var("HOME").ok().filter(|s| !s.is_empty()).map(PathBuf::from)
}

pub fn db_file() -> PathBuf { support_dir().join("db.sqlite") }
pub fn runs_dir() -> PathBuf { support_dir().join("runs") }
pub fn attachments_dir() -> PathBuf { support_dir().join("attachments") }
pub fn control_file() -> PathBuf { support_dir().join("control.json") }
pub fn engine_pid_file() -> PathBuf { support_dir().join("engine.pid") }
pub fn settings_file() -> PathBuf { support_dir().join("settings.json") }
/// 随应用/发布包内置的运行时目录（llama-server、ffmpeg、ffprobe 等）。
/// 优先级：VOUCHLENS_RUNTIME_DIR 环境变量 > macOS App 的 Contents/Resources/runtime/bin
/// > 可执行文件同级或上级的 runtime/bin。
pub fn runtime_bin_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("VOUCHLENS_RUNTIME_DIR") {
        let p = p.trim();
        if !p.is_empty() {
            let base = PathBuf::from(p);
            for c in [base.join("bin"), base.clone()] {
                if c.is_dir() { return std::fs::canonicalize(&c).ok().or(Some(c)); }
            }
        }
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    candidates.push(dir.join("../Resources/runtime/bin"));
    candidates.push(dir.join("runtime").join("bin"));
    if let Some(parent) = dir.parent() { candidates.push(parent.join("runtime").join("bin")); }
    #[cfg(target_os = "macos")]
    candidates.push(dir.join("../Resources/runtime"));
    for c in candidates {
        if c.is_dir() { return std::fs::canonicalize(&c).ok().or(Some(c)); }
    }
    None
}

pub fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join("vouchlens");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// 展开开头的 `~`（`~` 或 `~/...`），其余原样。
pub fn expand(path: &str) -> PathBuf {
    let p = path.trim();
    if p == "~" { return home_dir().unwrap_or_else(|| PathBuf::from("~")); }
    if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        if let Some(h) = home_dir() { return h.join(rest); }
    }
    PathBuf::from(p)
}

pub fn expand_str(path: &str) -> String { expand(path).to_string_lossy().into_owned() }

pub fn ensure_parent(path: &std::path::Path) {
    if let Some(p) = path.parent() { let _ = std::fs::create_dir_all(p); }
}

/// 给可执行文件名补上平台后缀（Windows 为 .exe）。
pub fn exe_name(name: &str) -> String {
    if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
        format!("{}.exe", name)
    } else { name.to_string() }
}
