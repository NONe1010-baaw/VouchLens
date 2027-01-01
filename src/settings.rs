use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

fn d_engine() -> String { "llama-server".into() }
fn d_port() -> u16 { 11435 }
fn d_models_root() -> String { "~/models".into() }
fn d_ctx() -> u32 { 32768 }
fn d_model() -> String { "qwen3-vl-4b".into() }
fn d_max_edge() -> u32 { 1400 }
fn d_video_fps() -> f64 { 1.0 }
fn d_max_frames() -> usize { 8 }
fn d_whisper_bin() -> String { "whisper-cli".into() }
fn d_whisper_model() -> String { "~/models/asr/whisper/ggml-large-v3-turbo.bin".into() }
fn d_ffmpeg() -> String { "ffmpeg".into() }
fn d_model_parallel() -> u16 { 1 }
fn d_monitor_interval_ms() -> u64 { 5000 }
fn d_monitor_max_frames() -> usize { 8 }
fn d_monitor_max_seconds() -> u64 { 60 }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    #[serde(rename = "engineBinary")]
    pub engine_binary: String,
    pub port: u16,
    #[serde(rename = "modelsRoot")]
    pub models_root: String,
    #[serde(rename = "contextLength")]
    pub context_length: u32,
    #[serde(rename = "defaultModelID")]
    pub default_model_id: String,
    #[serde(rename = "maxImageEdge")]
    pub max_image_edge: u32,
    #[serde(rename = "videoFPS")]
    pub video_fps: f64,
    #[serde(rename = "maxFrames")]
    pub max_frames: usize,
    #[serde(rename = "whisperBinary")]
    pub whisper_binary: String,
    #[serde(rename = "whisperModel")]
    pub whisper_model: String,
    #[serde(rename = "ffmpegPath")]
    pub ffmpeg_path: String,
    pub temperature: f64,
    #[serde(rename = "mcpEnabled")]
    pub mcp_enabled: bool,
    /// Optional path to a fitted calibration map JSON. Empty = uncalibrated confidence.
    #[serde(rename = "calibrationFile")]
    pub calibration_file: String,
    /// Number of llama-server slots (`--parallel`) used when batching. 1 is memory-safe.
    #[serde(rename = "modelParallel")]
    pub model_parallel: u16,
    /// Default multi-model cross-validation policy (CLI/MCP can override per request).
    #[serde(rename = "crossValidation")]
    pub cross_validation: crate::validation::ValidationPolicy,
    /// 监视阶段抓帧间隔（毫秒）。不要按秒轮询：小模型看图是秒级推理，5 秒一帧足够。
    #[serde(rename = "monitorIntervalMs")]
    pub monitor_interval_ms: u64,
    /// 监视阶段最多采集帧数。
    #[serde(rename = "monitorMaxFrames")]
    pub monitor_max_frames: usize,
    /// 监视阶段最长时长（秒）；到点自动结束进入判定。
    #[serde(rename = "monitorMaxSeconds")]
    pub monitor_max_seconds: u64,
}
impl Default for AppSettings {
    fn default() -> Self {
        Self {
            engine_binary: d_engine(), port: d_port(), models_root: d_models_root(),
            context_length: d_ctx(), default_model_id: d_model(), max_image_edge: d_max_edge(),
            video_fps: d_video_fps(), max_frames: d_max_frames(), whisper_binary: d_whisper_bin(),
            whisper_model: d_whisper_model(), ffmpeg_path: d_ffmpeg(), temperature: 0.0, mcp_enabled: true,
            calibration_file: String::new(), model_parallel: d_model_parallel(),
            cross_validation: crate::validation::ValidationPolicy::default(),
            monitor_interval_ms: d_monitor_interval_ms(), monitor_max_frames: d_monitor_max_frames(),
            monitor_max_seconds: d_monitor_max_seconds(),
        }
    }
}
impl AppSettings {
    /// 监视抓帧间隔，限制在 1–60 秒。
    pub fn monitor_interval(&self) -> Duration { Duration::from_millis(self.monitor_interval_ms.clamp(1000, 60000)) }
    /// 监视最多采集帧数，限制在 2–20。
    pub fn monitor_frame_limit(&self) -> usize { self.monitor_max_frames.clamp(2, 20) }
    /// 监视最长时长，限制在 10–600 秒。
    pub fn monitor_max_duration(&self) -> Duration { Duration::from_secs(self.monitor_max_seconds.clamp(10, 600)) }
    pub fn load() -> Self {
        let p = crate::paths::settings_file();
        std::fs::read_to_string(&p).ok()
            .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> Result<(), String> {
        let p = crate::paths::settings_file();
        crate::paths::ensure_parent(&p);
        std::fs::write(&p, serde_json::to_string_pretty(self).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    }
    pub fn models_root_path(&self) -> PathBuf { crate::paths::expand(&self.models_root) }
    pub fn resolved_ffmpeg(&self) -> String {
        crate::tools::resolve_tool(&self.ffmpeg_path).unwrap_or_else(|| crate::paths::expand_str(&self.ffmpeg_path))
    }
    pub fn resolved_ffprobe(&self) -> String {
        if let Some(p) = crate::tools::resolve_tool(&self.ffmpeg_path) {
            let pb = PathBuf::from(&p);
            let dir = pb.parent().map(|d| d.to_path_buf());
            let name = crate::paths::exe_name("ffprobe");
            if let Some(d) = dir { if let Some(fp) = crate::tools::resolve_tool(&d.join(name).to_string_lossy()) { return fp; } }
        }
        crate::tools::resolve_tool("ffprobe").unwrap_or_else(|| "ffprobe".into())
    }
    pub fn resolved_engine(&self) -> Option<String> { crate::tools::resolve_tool(&self.engine_binary) }
    pub fn resolved_whisper_binary(&self) -> String {
        crate::tools::resolve_tool(&self.whisper_binary).unwrap_or_else(|| crate::paths::expand_str(&self.whisper_binary))
    }
}
