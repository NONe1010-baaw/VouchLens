use crate::paths;
use crate::settings::AppSettings;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const LINK_JSON: &str = include_str!("../Resources/model_link.json");

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    #[serde(rename = "modelId")]
    pub model_id: String,
    pub state: String,
    #[serde(rename = "fileIndex")]
    pub file_index: usize,
    #[serde(rename = "fileCount")]
    pub file_count: usize,
    #[serde(rename = "currentFile")]
    pub current_file: String,
    #[serde(rename = "downloadedBytes")]
    pub downloaded_bytes: u64,
    #[serde(rename = "totalBytes")]
    pub total_bytes: u64,
    pub percent: f64,
    #[serde(rename = "speedBps")]
    pub speed_bps: f64,
    pub error: Option<String>,
}

fn progress_map() -> &'static Mutex<HashMap<String, DownloadProgress>> {
    static MAP: OnceLock<Mutex<HashMap<String, DownloadProgress>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}
fn active_slot() -> &'static Mutex<Option<String>> {
    static SLOT: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn progress_of(model_id: &str) -> Option<DownloadProgress> {
    progress_map().lock().ok()?.get(model_id).cloned()
}
pub fn active_download_model_id() -> Option<String> { active_slot().lock().ok()?.clone() }

pub fn link_document() -> Value {
    serde_json::from_str(LINK_JSON).unwrap_or(Value::Null)
}

pub struct LinkModel {
    pub id: String,
    pub display_name: String,
    pub params: String,
    pub quant: Option<String>,
    pub license: Option<String>,
    pub repo: Option<String>,
    pub capabilities: Vec<String>,
    pub total_bytes: u64,
    pub files: Vec<LinkFile>,
}
pub struct LinkFile {
    pub path: String,
    pub role: Option<String>,
    pub bytes: u64,
    pub sha256: Option<String>,
    pub urls: Vec<String>,
}

pub fn link_model(id: &str) -> Option<LinkModel> {
    let doc = link_document();
    let models = doc.get("models")?.as_array()?;
    let m = models.iter().find(|m| m.get("id").and_then(|v| v.as_str()) == Some(id))?;
    let files = m.get("files")?.as_array()?.iter().map(|f| LinkFile {
        path: f.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        role: f.get("role").and_then(|v| v.as_str()).map(String::from),
        bytes: f.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0),
        sha256: f.get("sha256").and_then(|v| v.as_str()).map(String::from),
        urls: f.get("urls").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|u| u.as_str().map(String::from)).collect()).unwrap_or_default(),
    }).collect();
    Some(LinkModel {
        id: m.get("id").and_then(|v| v.as_str()).unwrap_or(id).to_string(),
        display_name: m.get("displayName").and_then(|v| v.as_str()).unwrap_or(id).to_string(),
        params: m.get("params").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        quant: m.get("quant").and_then(|v| v.as_str()).map(String::from),
        license: m.get("license").and_then(|v| v.as_str()).map(String::from),
        repo: m.get("repo").and_then(|v| v.as_str()).map(String::from),
        capabilities: m.get("capabilities").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        total_bytes: m.get("totalBytes").and_then(|v| v.as_u64()).unwrap_or(0),
        files,
    })
}

pub fn missing_bytes(id: &str, settings: &AppSettings) -> u64 {
    if let Some(lm) = link_model(id) {
        lm.files.iter().filter_map(|f| {
            let p = settings.models_root_path().join(&f.path);
            let have = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            if have == f.bytes { None } else { Some(f.bytes.saturating_sub(have)) }
        }).sum()
    } else { 0 }
}

pub fn is_linked_ready(id: &str, settings: &AppSettings) -> bool {
    if let Some(lm) = link_model(id) {
        !lm.files.is_empty() && lm.files.iter().all(|f| {
            std::fs::metadata(settings.models_root_path().join(&f.path)).map(|m| m.len() == f.bytes).unwrap_or(false)
        })
    } else { false }
}

fn set_progress(p: DownloadProgress) {
    if let Ok(mut m) = progress_map().lock() { m.insert(p.model_id.clone(), p); }
}

/// 发起后台下载（非阻塞）。如果该模型已就绪，返回 state=ready；别的模型正在下返回错误。
pub fn start_download(model_id: &str, settings: AppSettings) -> Result<DownloadProgress, String> {
    let lm = link_model(model_id).ok_or_else(|| format!("模型 {} 不在下载清单中，无法下载", model_id))?;
    if is_linked_ready(model_id, &settings) {
        return Ok(DownloadProgress {
            model_id: model_id.into(), state: "ready".into(), file_index: lm.files.len(), file_count: lm.files.len(),
            current_file: String::new(), downloaded_bytes: lm.total_bytes, total_bytes: lm.total_bytes,
            percent: 100.0, speed_bps: 0.0, error: None,
        });
    }
    {
        let mut slot = active_slot().lock().map_err(|e| e.to_string())?;
        if let Some(cur) = slot.as_ref() {
            if cur == model_id { return progress_of(model_id).ok_or_else(|| "download_in_progress".into()); }
            return Err(format!("download_in_progress：{} 正在下载", cur));
        }
        *slot = Some(model_id.to_string());
    }
    let initial = DownloadProgress {
        model_id: model_id.into(), state: "downloading".into(), file_index: 0, file_count: lm.files.len(),
        current_file: lm.files.first().map(|f| f.path.clone()).unwrap_or_default(),
        downloaded_bytes: 0, total_bytes: lm.total_bytes, percent: 0.0, speed_bps: 0.0, error: None,
    };
    set_progress(initial.clone());
    let id_owned = model_id.to_string();
    std::thread::spawn(move || {
        let result = download_blocking(&id_owned, &settings);
        if let Err(e) = result {
            let mut p = progress_of(&id_owned).unwrap_or(DownloadProgress {
                model_id: id_owned.clone(), state: "failed".into(), file_index: 0, file_count: lm.files.len(),
                current_file: String::new(), downloaded_bytes: 0, total_bytes: lm.total_bytes,
                percent: 0.0, speed_bps: 0.0, error: None,
            });
            p.state = "failed".into(); p.error = Some(e); p.speed_bps = 0.0;
            set_progress(p);
        }
        if let Ok(mut slot) = active_slot().lock() { *slot = None; }
    });
    Ok(initial)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect())
}

fn download_blocking(model_id: &str, settings: &AppSettings) -> Result<(), String> {
    let lm = link_model(model_id).ok_or_else(|| "unknown model".to_string())?;
    let root = settings.models_root_path();
    let total = lm.total_bytes;
    let file_count = lm.files.len();
    let mut done_bytes: u64 = 0;

    for (fi, f) in lm.files.iter().enumerate() {
        let target = root.join(&f.path);
        let already = std::fs::metadata(&target).map(|m| m.len() == f.bytes).unwrap_or(false);
        if already { done_bytes += f.bytes; continue; }
        paths::ensure_parent(&target);
        let part = target.with_extension(format!("{}.part", target.extension().and_then(|e| e.to_str()).unwrap_or("bin")));
        let mut downloaded_ok = false;
        let mut last_err = String::new();

        for url in &f.urls {
            let mut existing = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            if existing > f.bytes { let _ = std::fs::remove_file(&part); existing = 0; }
            let client = reqwest::blocking::Client::builder()
                .connect_timeout(Duration::from_secs(20))
                .timeout(Duration::from_secs(1800))
                .redirect(reqwest::redirect::Policy::limited(10))
                .build().map_err(|e| e.to_string())?;
            let mut req = client.get(url);
            if existing > 0 { req = req.header("Range", format!("bytes={}-", existing)); }
            let resp = match req.send() { Ok(r) => r, Err(e) => { last_err = format!("{}", e); continue; } };
            let status = resp.status().as_u16();
            if status >= 400 { last_err = format!("HTTP {}", status); continue; }
            let append = existing > 0 && status == 206;
            let mut file = if append {
                OpenOptions::new().append(true).open(&part).map_err(|e| e.to_string())?
            } else {
                existing = 0;
                File::create(&part).map_err(|e| e.to_string())?
            };
            let mut reader = resp;
            let mut buf = vec![0u8; 256 * 1024];
            let started = Instant::now();
            let base_done = done_bytes;
            let mut cur = existing;
            let mut failed = false;
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if let Err(e) = file.write_all(&buf[..n]) { last_err = e.to_string(); failed = true; break; }
                        cur += n as u64;
                        let elapsed = started.elapsed().as_secs_f64().max(0.001);
                        let downloaded_so_far = base_done + cur;
                        set_progress(DownloadProgress {
                            model_id: model_id.into(), state: "downloading".into(), file_index: fi, file_count,
                            current_file: f.path.clone(),
                            downloaded_bytes: downloaded_so_far.min(total), total_bytes: total,
                            percent: if total > 0 { (downloaded_so_far.min(total) as f64 / total as f64) * 100.0 } else { 0.0 },
                            speed_bps: (cur - existing) as f64 / elapsed,
                            error: None,
                        });
                        if cur >= f.bytes { break; }
                    }
                    Err(e) => { last_err = format!("{}", e); failed = true; break; }
                }
            }
            drop(file);
            if failed { continue; }
            if cur != f.bytes {
                last_err = format!("下载不完整：{}/{}", cur, f.bytes);
                continue;
            }
            set_progress(DownloadProgress {
                model_id: model_id.into(), state: "verifying".into(), file_index: fi, file_count,
                current_file: f.path.clone(), downloaded_bytes: (base_done + cur).min(total), total_bytes: total,
                percent: if total > 0 { ((base_done + cur).min(total) as f64 / total as f64) * 100.0 } else { 0.0 },
                speed_bps: 0.0, error: None,
            });
            if let Some(expected) = &f.sha256 {
                let actual = sha256_file(&part)?;
                if !actual.eq_ignore_ascii_case(expected.trim()) {
                    last_err = format!("SHA-256 校验失败（期望 {}，实际 {}）", &expected[..expected.len().min(12)], &actual[..12]);
                    let _ = std::fs::remove_file(&part);
                    continue;
                }
            }
            std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
            done_bytes += f.bytes;
            downloaded_ok = true;
            break;
        }
        if !downloaded_ok {
            return Err(format!("{} 下载失败：{}", f.path, last_err));
        }
    }

    set_progress(DownloadProgress {
        model_id: model_id.into(), state: "ready".into(), file_index: file_count, file_count,
        current_file: String::new(), downloaded_bytes: total, total_bytes: total,
        percent: 100.0, speed_bps: 0.0, error: None,
    });
    Ok(())
}
