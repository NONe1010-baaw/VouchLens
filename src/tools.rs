use std::path::{Path, PathBuf};

/// 在 PATH（Windows 另加 PATHEXT）里查找可执行文件；传入路径则展开 ~ 后检查是否存在。
pub fn resolve_tool(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() { return None; }
    let has_sep = name.contains('/') || name.contains('\\');
    if has_sep || Path::new(name).is_absolute() {
        let p = crate::paths::expand(name);
        return if is_executable(&p) { Some(p.to_string_lossy().into_owned()) } else { None };
    }
    let exts: Vec<String> = if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let mut v: Vec<String> = vec![String::new()];
        for e in pathext.split(';') { if !e.trim().is_empty() { v.push(e.trim().to_lowercase()); } }
        v
    } else { vec![String::new()] };
    // 1) 随发布包内置的运行时优先，避免要求用户单独安装 llama-server / ffmpeg。
    if let Some(bin_dir) = crate::paths::runtime_bin_dir() {
        for ext in &exts {
            let fname = if ext.is_empty() { name.to_string() } else { format!("{}{}", name, ext) };
            let cand = bin_dir.join(&fname);
            if is_executable(&cand) { return Some(cand.to_string_lossy().into_owned()); }
        }
    }
    // 2) PATH
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for ext in &exts {
            let fname = if ext.is_empty() { name.to_string() } else { format!("{}{}", name, ext) };
            let cand = dir.join(&fname);
            if is_executable(&cand) { return Some(cand.to_string_lossy().into_owned()); }
        }
    }
    None
}

pub fn is_executable(p: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(p) else { return false; };
    if !meta.is_file() { return false; }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    { true }
}

/// 给子进程补 PATH：确保 ffmpeg 目录、常见包管理器目录在前，且 PATH 用平台分隔符。
pub fn enriched_path(ffmpeg: &str) -> String {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(bin_dir) = crate::paths::runtime_bin_dir() { dirs.push(bin_dir); }
    if let Some(bin) = resolve_tool(ffmpeg) {
        if let Some(d) = PathBuf::from(bin).parent() { dirs.push(d.to_path_buf()); }
    }
    #[cfg(target_os = "macos")]
    for d in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"] { dirs.push(PathBuf::from(d)); }
    if let Some(cur) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&cur));
    }
    let mut seen = std::collections::HashSet::new();
    let uniq: Vec<PathBuf> = dirs.into_iter().filter(|d| !d.as_os_str().is_empty() && seen.insert(d.clone())).collect();
    std::env::join_paths(uniq).ok().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 创建隐藏窗口的子进程命令（Windows 不弹黑框；Unix 无副作用）。
pub fn hidden_command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}
