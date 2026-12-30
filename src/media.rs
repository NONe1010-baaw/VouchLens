use crate::paths;
use base64::Engine as _;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub const MAX_VIDEO_FRAME_EDGE: u32 = 1280;

fn run_capture(prog: &str, args: &[String]) -> Result<(bool, String, String), String> {
    let out = crate::tools::hidden_command(prog)
        .args(args)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .output().map_err(|e| format!("无法启动 {}：{}", prog, e))?;
    Ok((out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned()))
}

fn ffprobe_json(ffprobe: &str, args: &[String]) -> Result<Value, String> {
    let mut all = vec!["-v".into(), "error".into()];
    all.extend(args.iter().cloned());
    all.push("-of".into()); all.push("json".into());
    let (ok, out, err) = run_capture(ffprobe, &all)?;
    if !ok { return Err(format!("ffprobe 失败：{}", err.chars().take(300).collect::<String>())); }
    serde_json::from_str(&out).map_err(|e| format!("ffprobe 输出不是 JSON：{}", e))
}

fn parse_dims(v: &Value) -> Option<(u32, u32)> {
    let streams = v.get("streams")?.as_array()?;
    let s = streams.first()?;
    let w = s.get("width")?.as_u64()? as u32;
    let h = s.get("height")?.as_u64()? as u32;
    if w == 0 || h == 0 { None } else { Some((w, h)) }
}

fn parse_duration(v: &Value) -> f64 {
    v.get("format").and_then(|f| f.get("duration")).and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok()).filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0)
}

fn fit_long_edge(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= max_edge || long == 0 { return (w, h); }
    let scale = max_edge as f64 / long as f64;
    (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1))
}

/// 图片预处理：限制长边、转 JPEG，返回 JPEG 字节与尺寸（跨平台，使用 ffmpeg/ffprobe）。
pub fn prepare_image(path: &str, max_edge: u32, ffmpeg: &str, ffprobe: &str) -> Result<(Vec<u8>, u32, u32), String> {
    let src = paths::expand(path);
    if !src.is_file() { return Err(format!("无法读取媒体文件：{}", path)); }
    let src_s = src.to_string_lossy().into_owned();
    let dims = ffprobe_json(ffprobe, &[
        "-select_streams".into(), "v:0".into(),
        "-show_entries".into(), "stream=width,height".into(),
        src_s.clone(),
    ]).ok().and_then(|v| parse_dims(&v));
    let (target_w, target_h) = match dims {
        Some((w, h)) => fit_long_edge(w, h, max_edge),
        None => (max_edge, max_edge),
    };
    let out = paths::temp_dir().join(format!("img-{}.jpg", crate::models::gen_id()));
    let mut args: Vec<String> = vec!["-y".into(), "-v".into(), "error".into(), "-i".into(), src_s.clone()];
    if let Some((w, h)) = dims {
        if target_w != w || target_h != h { args.push("-vf".into()); args.push(format!("scale={}:{}", target_w, target_h)); }
    } else {
        args.push("-vf".into());
        args.push(format!("scale='min({0},iw)':'min({0},ih)':force_original_aspect_ratio=decrease", max_edge));
    }
    args.extend(["-frames:v".into(), "1".into(), "-q:v".into(), "2".into(), out.to_string_lossy().into_owned()]);
    let (ok, _, err) = run_capture(ffmpeg, &args)?;
    if !ok || !out.is_file() {
        let _ = std::fs::remove_file(&out);
        return Err(format!("ffmpeg 图片处理失败：{}", err.chars().take(300).collect::<String>()));
    }
    let data = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    if data.is_empty() { return Err("图片预处理输出为空".into()); }
    Ok((data, target_w, target_h))
}

pub fn image_data_url(jpeg: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg))
}

#[derive(Debug, Clone, Copy)]
pub struct VideoInfo { pub duration_sec: f64, pub width: u32, pub height: u32 }

pub fn video_info(path: &str, ffprobe: &str) -> Result<VideoInfo, String> {
    let src = paths::expand(path);
    let v = ffprobe_json(ffprobe, &[
        "-select_streams".into(), "v:0".into(),
        "-show_entries".into(), "format=duration:stream=width,height".into(),
        src.to_string_lossy().into_owned(),
    ])?;
    let (w, h) = parse_dims(&v).ok_or_else(|| format!("无法读取视频尺寸：{}", path))?;
    Ok(VideoInfo { duration_sec: parse_duration(&v), width: w, height: h })
}

pub fn ensure_mp4(path: &str, ffmpeg: &str) -> Result<String, String> {
    let src = paths::expand(path);
    let s = src.to_string_lossy().into_owned();
    if s.to_lowercase().ends_with(".mp4") { return Ok(s); }
    let out = paths::temp_dir().join(format!("video-{}.mp4", crate::models::gen_id()));
    let args: Vec<String> = vec![
        "-y".into(), "-v".into(), "error".into(), "-i".into(), s.clone(),
        "-c:v".into(), "libx264".into(), "-preset".into(), "veryfast".into(), "-crf".into(), "26".into(),
        "-c:a".into(), "aac".into(), "-movflags".into(), "+faststart".into(),
        out.to_string_lossy().into_owned(),
    ];
    let (ok, _, err) = run_capture(ffmpeg, &args)?;
    if !ok || !out.is_file() {
        let _ = std::fs::remove_file(&out);
        return Err(format!("ffmpeg 转 mp4 失败：{}", err.chars().take(300).collect::<String>()));
    }
    Ok(out.to_string_lossy().into_owned())
}

#[derive(Debug, Clone)]
pub struct Frame { pub time_sec: f64, pub path: String }

/// 按时间均匀抽帧到 out_dir；最多 max_frames 帧（且不超过视频秒数），长边 1280。
pub fn extract_frames(path: &str, max_frames: usize, max_edge: u32, ffmpeg: &str, ffprobe: &str, out_dir: &Path) -> Result<Vec<Frame>, String> {
    let info = video_info(path, ffprobe)?;
    if info.duration_sec <= 0.0 { return Err(format!("视频时长无效：{}", path)); }
    let n = max_frames.max(1).min((info.duration_sec.ceil() as usize).max(1));
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let src = paths::expand(path).to_string_lossy().into_owned();
    let (w, h) = fit_long_edge(info.width, info.height, max_edge);
    let mut frames = Vec::new();
    for i in 0..n {
        let t = info.duration_sec * (i as f64 + 0.5) / n as f64;
        let out = out_dir.join(format!("frame_{:02}.jpg", i));
        let args: Vec<String> = vec![
            "-y".into(), "-v".into(), "error".into(),
            "-ss".into(), format!("{:.3}", t), "-i".into(), src.clone(),
            "-frames:v".into(), "1".into(), "-vf".into(), format!("scale={}:{}", w, h),
            "-q:v".into(), "3".into(), out.to_string_lossy().into_owned(),
        ];
        if let Ok((true, _, _)) = run_capture(ffmpeg, &args) {
            if out.is_file() {
                frames.push(Frame { time_sec: t, path: out.to_string_lossy().into_owned() });
            }
        }
    }
    Ok(frames)
}

/// 音频转 16kHz 单声道 WAV（供 whisper-cli 与 omni 模型直听）。
pub fn wav16k_mono(path: &str, ffmpeg: &str) -> Result<PathBuf, String> {
    let src = paths::expand(path);
    if !src.is_file() { return Err(format!("无法读取媒体文件：{}", path)); }
    let out = paths::temp_dir().join(format!("audio-{}.wav", crate::models::gen_id()));
    let args: Vec<String> = vec![
        "-y".into(), "-v".into(), "error".into(), "-i".into(), src.to_string_lossy().into_owned(),
        "-vn".into(), "-ac".into(), "1".into(), "-ar".into(), "16000".into(),
        "-c:a".into(), "pcm_s16le".into(), out.to_string_lossy().into_owned(),
    ];
    let (ok, _, err) = run_capture(ffmpeg, &args)?;
    if !ok || !out.is_file() {
        let _ = std::fs::remove_file(&out);
        return Err(format!("ffmpeg 音频处理失败（退出码）：{}", err.chars().take(300).collect::<String>()));
    }
    Ok(out)
}

pub fn media_duration(path: &str, ffprobe: &str) -> f64 {
    let src = paths::expand(path);
    let v = match ffprobe_json(ffprobe, &["-show_entries".into(), "format=duration".into(), src.to_string_lossy().into_owned()]) {
        Ok(v) => v, Err(_) => return 0.0,
    };
    parse_duration(&v)
}

pub fn format_seconds(sec: f64) -> String {
    let m = (sec / 60.0).floor() as i64;
    let s = sec - m as f64 * 60.0;
    format!("{:02}:{:04.1}", m, s)
}
