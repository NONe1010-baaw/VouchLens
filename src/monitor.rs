use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// 监视目标类型：整个屏幕，或指定程序的一个窗口。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MonitorKind {
    Screen,
    Window,
}

/// 监视目标。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MonitorTarget {
    pub kind: MonitorKind,
    #[serde(rename = "windowId", default)]
    pub window_id: u64,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pid: u32,
}

impl MonitorTarget {
    pub fn screen() -> Self {
        Self { kind: MonitorKind::Screen, window_id: 0, owner: String::new(), title: String::new(), pid: 0 }
    }
    pub fn is_screen(&self) -> bool { self.kind == MonitorKind::Screen }
    /// 完整显示名：全屏（整个屏幕） / Safari浏览器 — 窗口标题
    pub fn label(&self) -> String {
        if self.is_screen() { return "全屏（整个屏幕）".into(); }
        let owner = if self.owner.trim().is_empty() { "未知程序" } else { self.owner.trim() };
        let title = self.title.trim();
        if title.is_empty() { format!("{}（窗口 {}）", owner, self.window_id) } else { format!("{} — {}", owner, title) }
    }
    /// 用来写进度提示的短名。
    pub fn short_label(&self) -> String {
        if self.is_screen() { "全屏".into() }
        else if !self.owner.trim().is_empty() { self.owner.trim().to_string() }
        else { format!("窗口 {}", self.window_id) }
    }
}

/// 从窗口列表 JSON（CGWindowListCopyWindowInfo 的结果）解析出可选的指定程序窗口。
/// 过滤：本进程自己的窗口、过小的浮窗/提示条、没有程序名的窗口，并按「程序 + 标题」去重。
pub fn parse_targets_json(json: &str, self_pid: u32) -> Vec<MonitorTarget> {
    #[derive(Deserialize)]
    struct RawWindow {
        id: u64,
        #[serde(default)]
        owner: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        pid: u32,
        #[serde(default)]
        w: f64,
        #[serde(default)]
        h: f64,
    }
    let Ok(list) = serde_json::from_str::<Vec<RawWindow>>(json) else { return Vec::new(); };
    let mut out: Vec<MonitorTarget> = Vec::new();
    let mut seen: Vec<(String, String)> = Vec::new();
    for w in list {
        if self_pid != 0 && w.pid == self_pid { continue; }
        if w.w < 120.0 || w.h < 80.0 { continue; }
        let owner = w.owner.trim().to_string();
        if owner.is_empty() { continue; }
        let title = w.name.trim().to_string();
        let key = (owner.clone(), title.clone());
        if seen.contains(&key) { continue; }
        seen.push(key);
        out.push(MonitorTarget { kind: MonitorKind::Window, window_id: w.id, owner, title, pid: w.pid });
    }
    out
}

/// 列出可监视的目标：第一项永远是全屏，然后是屏幕上的程序窗口（仅 macOS 支持指定程序）。
pub fn list_targets() -> Vec<MonitorTarget> {
    let mut out = vec![MonitorTarget::screen()];
    out.extend(list_window_targets());
    out
}

#[cfg(target_os = "macos")]
fn mac_tool(fixed_path: &str, fallback: &str) -> String {
    if Path::new(fixed_path).is_file() { fixed_path.to_string() } else { fallback.to_string() }
}

#[cfg(target_os = "macos")]
fn list_window_targets() -> Vec<MonitorTarget> {
    const SCRIPT: &str = r#"ObjC.import("CoreGraphics");ObjC.import("Foundation");var opts=$.kCGWindowListOptionOnScreenOnly|$.kCGWindowListExcludeDesktopElements;var arr=ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(opts,0)))||[];var out=[];for(var i=0;i<arr.length;i++){var w=arr[i];if(w.kCGWindowLayer!==0)continue;var b=w.kCGWindowBounds||{};out.push({id:w.kCGWindowNumber,owner:String(w.kCGWindowOwnerName||""),name:String(w.kCGWindowName||""),pid:w.kCGWindowOwnerPID,w:Number(b.Width||0),h:Number(b.Height||0)});}JSON.stringify(out);"#;
    let mut cmd = crate::tools::hidden_command(&mac_tool("/usr/bin/osascript", "osascript"));
    cmd.args(["-l", "JavaScript", "-e", SCRIPT]);
    match run_command_with_timeout(cmd, Duration::from_secs(6)) {
        Ok(o) if o.status.success() => parse_targets_json(&String::from_utf8_lossy(&o.stdout), std::process::id()),
        _ => Vec::new(),
    }
}

#[cfg(not(target_os = "macos"))]
fn list_window_targets() -> Vec<MonitorTarget> {
    // Windows / Linux 目前只支持全屏兜底；指定程序窗口仅 macOS 实现。
    Vec::new()
}

fn run_command_with_timeout(mut cmd: Command, timeout: Duration) -> Result<std::process::Output, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("启动命令失败：{}", e))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("命令执行超时".into());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    child.wait_with_output().map_err(|e| e.to_string())
}

/// 把一帧画面抓到 `raw_path`（macOS 走 screencapture；Windows 走 PowerShell；Linux 依次尝试 grim / import / scrot）。
pub fn capture_frame(target: &MonitorTarget, raw_path: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(raw_path);
    match target.kind {
        MonitorKind::Screen => capture_screen(raw_path)?,
        MonitorKind::Window => capture_window(target, raw_path)?,
    }
    if !raw_path.is_file() || std::fs::metadata(raw_path).map(|m| m.len()).unwrap_or(0) == 0 {
        return Err("没有生成截图文件".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn capture_screen(raw_path: &Path) -> Result<(), String> {
    let bin = mac_tool("/usr/sbin/screencapture", "screencapture");
    let mut cmd = crate::tools::hidden_command(&bin);
    cmd.args(["-x", "-t", "jpg", &raw_path.to_string_lossy()]);
    let out = run_command_with_timeout(cmd, Duration::from_secs(15))?;
    if !out.status.success() {
        return Err(format!("screencapture 失败：{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn capture_window(target: &MonitorTarget, raw_path: &Path) -> Result<(), String> {
    let bin = mac_tool("/usr/sbin/screencapture", "screencapture");
    let mut cmd = crate::tools::hidden_command(&bin);
    cmd.args(["-x", "-o", "-l", &target.window_id.to_string(), "-t", "jpg", &raw_path.to_string_lossy()]);
    let out = run_command_with_timeout(cmd, Duration::from_secs(15))?;
    if !out.status.success() {
        return Err(format!("screencapture 窗口抓图失败：{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn capture_screen(raw_path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let out_str = raw_path.to_string_lossy().replace('\\', "/").replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp=New-Object System.Drawing.Bitmap $b.Width,$b.Height; $g=[System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); $bmp.Save('{}',[System.Drawing.Imaging.ImageFormat]::Jpeg); $g.Dispose(); $bmp.Dispose()",
            out_str
        );
        let mut cmd = crate::tools::hidden_command("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        let out = run_command_with_timeout(cmd, Duration::from_secs(20))?;
        if !out.status.success() {
            return Err(format!("PowerShell 截屏失败：{}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        // Linux：依次尝试 Wayland(grim)、X11(ImageMagick import)、scrot；都没有则给出提示。
        let out_str = raw_path.to_string_lossy().into_owned();
        let attempts: Vec<(&str, Vec<String>)> = vec![
            ("grim", vec![out_str.clone()]),
            ("import", vec!["-window".into(), "root".into(), out_str.clone()]),
            ("scrot", vec!["-o".into(), out_str.clone()]),
        ];
        let mut errs: Vec<String> = Vec::new();
        for (tool, args) in attempts {
            let Some(bin) = crate::tools::resolve_tool(tool) else { errs.push(format!("未安装 {}", tool)); continue; };
            let mut cmd = crate::tools::hidden_command(&bin);
            cmd.args(&args);
            match run_command_with_timeout(cmd, Duration::from_secs(15)) {
                Ok(o) if o.status.success() => return Ok(()),
                Ok(o) => errs.push(format!("{} 失败：{}", tool, String::from_utf8_lossy(&o.stderr).trim())),
                Err(e) => errs.push(format!("{}：{}", tool, e)),
            }
            let _ = std::fs::remove_file(raw_path);
        }
        Err(format!("Linux 抓屏失败（请安装 grim、ImageMagick 的 import 或 scrot）：{}", errs.join("；")))
    }
}

#[cfg(not(target_os = "macos"))]
fn capture_window(_target: &MonitorTarget, _raw_path: &Path) -> Result<(), String> {
    Err("当前平台暂不支持指定程序窗口监视，请选择「全屏（整个屏幕）」".into())
}

/// 监视帧的证据标识，沿用视频抽帧的写法：帧1@00:00.0。
pub fn frame_label(index: usize, elapsed_ms: u64) -> String {
    let tenths = elapsed_ms / 100;
    let mins = tenths / 600;
    let secs = (tenths % 600) as f64 / 10.0;
    format!("帧{}@{:02}:{:04.1}", index, mins, secs)
}

/// 监视采集参数。
#[derive(Debug, Clone)]
pub struct WatchConfig {
    pub target: MonitorTarget,
    pub out_dir: PathBuf,
    pub interval: Duration,
    pub max_frames: usize,
    pub max_duration: Duration,
    pub max_edge: u32,
    pub ffmpeg: String,
    pub ffprobe: String,
}

/// 采集到的一帧（已按 max_edge 缩放并保存为 JPEG 证据）。
#[derive(Debug, Clone)]
pub struct CapturedFrame {
    /// 采集序号（从 1 开始）。
    pub index: usize,
    /// 相对开始监视的毫秒数。
    pub elapsed_ms: u64,
    /// 缩放后的 JPEG 文件路径（也是报告里引用的原图）。
    pub path: String,
    pub width: u32,
    pub height: u32,
}

impl CapturedFrame {
    pub fn label(&self) -> String { frame_label(self.index, self.elapsed_ms) }
}

#[derive(Debug, Clone)]
pub struct WatchResult {
    pub frames: Vec<CapturedFrame>,
    pub stopped_early: bool,
    pub elapsed_ms: u64,
    pub warnings: Vec<String>,
}

/// 监视采集：按节奏抓帧（默认每 5 秒一帧），直到用户点「结束并判定」、达到帧数上限或时长上限。
/// 采集阶段不加载模型；每帧抓下来后立刻缩放保存为 JPEG 证据。
pub fn watch_frames(cfg: &WatchConfig, stop_early: Option<&AtomicBool>, cancel: Option<&AtomicBool>,
                    progress: &mut dyn FnMut(&str)) -> Result<WatchResult, String> {
    let cancelled = || cancel.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
    let stop_now = || stop_early.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false);
    if cancelled() { return Err(crate::runner::CANCELLED.into()); }
    std::fs::create_dir_all(&cfg.out_dir).map_err(|e| format!("创建监视目录失败：{}", e))?;
    let start = Instant::now();
    let max_frames = cfg.max_frames.max(1);
    let mut frames: Vec<CapturedFrame> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut stopped_early = false;
    let mut consecutive_failures = 0usize;
    let mut last_error: Option<String> = None;
    let raw_path = cfg.out_dir.join("_capture_raw.jpg");

    'outer: loop {
        if cancelled() { let _ = std::fs::remove_file(&raw_path); return Err(crate::runner::CANCELLED.into()); }
        if !frames.is_empty() && stop_now() { stopped_early = true; break; }
        let t_ms = start.elapsed().as_millis() as u64;
        let ordinal = frames.len() + 1;
        let captured = capture_frame(&cfg.target, &raw_path).and_then(|_| {
            crate::media::prepare_image(&raw_path.to_string_lossy(), cfg.max_edge, &cfg.ffmpeg, &cfg.ffprobe)
        });
        match captured {
            Ok((jpeg, w, h)) => {
                let _ = std::fs::remove_file(&raw_path);
                let out_path = cfg.out_dir.join(format!("frame_{:02}.jpg", ordinal));
                std::fs::write(&out_path, &jpeg).map_err(|e| format!("保存监视帧失败：{}", e))?;
                frames.push(CapturedFrame { index: ordinal, elapsed_ms: t_ms, path: out_path.to_string_lossy().into_owned(), width: w, height: h });
                consecutive_failures = 0;
                progress(&format!("正在监视（{}）：已采集 {} 帧 · 已观察 {:.0} 秒", cfg.target.short_label(), frames.len(), t_ms as f64 / 1000.0));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&raw_path);
                last_error = Some(e.clone());
                consecutive_failures += 1;
                warnings.push(e);
                if frames.is_empty() || consecutive_failures >= 2 { break 'outer; }
            }
        }
        if frames.len() >= max_frames { break; }
        if start.elapsed() >= cfg.max_duration { break; }
        // 间隔时间切片等待，及时响应「结束并判定」「取消」和时长上限
        let interval_ms = cfg.interval.as_millis().max(200) as u64;
        let mut slept = 0u64;
        while slept < interval_ms {
            if cancelled() { let _ = std::fs::remove_file(&raw_path); return Err(crate::runner::CANCELLED.into()); }
            if stop_now() { stopped_early = true; break 'outer; }
            if start.elapsed() >= cfg.max_duration { break 'outer; }
            std::thread::sleep(Duration::from_millis(100));
            slept += 100;
        }
    }
    let elapsed_ms = start.elapsed().as_millis() as u64;
    if frames.is_empty() {
        return Err(format!("屏幕捕获失败：{}", last_error.unwrap_or_else(|| "没有采集到任何画面".into())));
    }
    progress(&format!("监视完成：共 {} 帧，已观察 {:.1} 秒{}", frames.len(), elapsed_ms as f64 / 1000.0,
                      if stopped_early { "（手动结束）" } else { "" }));
    Ok(WatchResult { frames, stopped_early, elapsed_ms, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_window_json_filters_self_small_and_duplicates() {
        let json = r#"[
            {"id":1,"owner":"Safari浏览器","name":"首页 - 示例","pid":100,"w":1200,"h":800},
            {"id":2,"owner":"Safari浏览器","name":"首页 - 示例","pid":100,"w":1200,"h":800},
            {"id":3,"owner":"VouchLens","name":"VouchLens","pid":999,"w":1180,"h":800},
            {"id":4,"owner":"小浮窗","name":"tooltip","pid":101,"w":40,"h":30},
            {"id":5,"owner":"访达","name":"","pid":102,"w":900,"h":600}
        ]"#;
        let targets = parse_targets_json(json, 999);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].kind, MonitorKind::Window);
        assert_eq!(targets[0].window_id, 1);
        assert_eq!(targets[0].label(), "Safari浏览器 — 首页 - 示例");
        assert_eq!(targets[1].label(), "访达（窗口 5）");
        assert_eq!(targets[1].short_label(), "访达");
    }

    #[test]
    fn returns_empty_for_invalid_json() {
        assert!(parse_targets_json("not json", 0).is_empty());
    }

    #[test]
    fn frame_labels_match_video_frame_style() {
        assert_eq!(frame_label(1, 0), "帧1@00:00.0");
        assert_eq!(frame_label(3, 12_340), "帧3@00:12.3");
        assert_eq!(frame_label(10, 75_000), "帧10@01:15.0");
    }

    #[test]
    fn screen_target_labels() {
        assert_eq!(MonitorTarget::screen().label(), "全屏（整个屏幕）");
        assert_eq!(MonitorTarget::screen().short_label(), "全屏");
        assert!(MonitorTarget::screen().is_screen());
    }
}
