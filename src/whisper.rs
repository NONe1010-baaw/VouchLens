use crate::paths;
use crate::settings::AppSettings;
use serde_json::Value;
use std::process::Stdio;

pub struct WhisperCLI {
    pub binary: String,
    pub model: String,
}
impl WhisperCLI {
    pub fn from_settings(s: &AppSettings) -> Self {
        Self { binary: s.resolved_whisper_binary(), model: paths::expand_str(&s.whisper_model) }
    }
    pub fn is_available(&self) -> bool {
        std::path::Path::new(&self.binary).is_file() && std::path::Path::new(&self.model).is_file()
    }
    /// 转写 wav，返回带毫秒起止时间的分段。
    pub fn transcribe(&self, wav: &std::path::Path, language: &str) -> Result<Vec<(f64, f64, String)>, String> {
        if !self.is_available() { return Err("whisper-cli 或模型文件不可用".into()); }
        let prefix = paths::temp_dir().join(format!("asr-{}", crate::models::gen_id()));
        let prefix_s = prefix.to_string_lossy().into_owned();
        let json_path = format!("{}.json", prefix_s);
        let _ = std::fs::remove_file(&json_path);
        let out = crate::tools::hidden_command(&self.binary)
            .args(["-m", &self.model, "-f", &wav.to_string_lossy(), "-l", language, "-oj", "-of", &prefix_s, "-np"])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped())
            .output().map_err(|e| format!("无法启动 whisper-cli：{}", e))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let _ = std::fs::remove_file(&json_path);
            return Err(format!("whisper-cli 失败（{}）：{}", out.status.code().unwrap_or(-1), err.chars().take(300).collect::<String>()));
        }
        let data = std::fs::read_to_string(&json_path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&json_path);
        let v: Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        let arr = v.get("transcription").and_then(|t| t.as_array()).cloned().unwrap_or_default();
        let mut segs = Vec::new();
        for item in arr {
            let text = item.get("text").and_then(|t| t.as_str()).unwrap_or("").trim().to_string();
            if text.is_empty() { continue; }
            let offs = item.get("offsets");
            let from = offs.and_then(|o| o.get("from")).and_then(|x| x.as_f64()).unwrap_or(0.0);
            let to = offs.and_then(|o| o.get("to")).and_then(|x| x.as_f64()).unwrap_or(0.0);
            segs.push((from / 1000.0, to / 1000.0, text));
        }
        Ok(segs)
    }
}

pub fn format_segments(segs: &[(f64, f64, String)]) -> String {
    segs.iter().map(|(a, b, t)| {
        format!("[{}-{}] {}", crate::media::format_seconds(*a), crate::media::format_seconds(*b), t)
    }).collect::<Vec<_>>().join("\n")
}
