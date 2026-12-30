use crate::settings::AppSettings;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ModelPreset {
    pub id: &'static str,
    pub display_name: &'static str,
    pub model_file: &'static str,
    pub mmproj_file: &'static str,
    pub alias: &'static str,
    pub context_length: u32,
    pub supports_audio: bool,
    pub supports_video: bool,
    pub native_video_max_seconds: f64,
    pub max_video_frames: usize,
    pub params: &'static str,
    pub notes: &'static str,
}
impl ModelPreset {
    pub fn model_path(&self, s: &AppSettings) -> String {
        s.models_root_path().join(self.model_file).to_string_lossy().into_owned()
    }
    pub fn mmproj_path(&self, s: &AppSettings) -> String {
        s.models_root_path().join(self.mmproj_file).to_string_lossy().into_owned()
    }
    pub fn is_available(&self, s: &AppSettings) -> bool {
        std::path::Path::new(&self.model_path(s)).is_file() && std::path::Path::new(&self.mmproj_path(s)).is_file()
    }
    pub fn requires_thinking_off(&self) -> bool { self.id == "qwen3.5-4b" }
}

pub const PRESETS: &[ModelPreset] = &[
    ModelPreset {
        id: "qwen3-vl-4b", display_name: "Qwen3-VL-4B",
        model_file: "qwen3-vl-4b-instruct/Qwen3VL-4B-Instruct-Q4_K_M.gguf",
        mmproj_file: "qwen3-vl-4b-instruct/mmproj-Qwen3VL-4B-Instruct-F16.gguf",
        alias: "qwen3-vl-4b", context_length: 16384,
        supports_audio: false, supports_video: true, native_video_max_seconds: 0.0, max_video_frames: 6,
        params: "4B", notes: "视觉主力：截图、界面文字判定最强；视频走抽帧，音频经本机转写后输入",
    },
    ModelPreset {
        id: "lfm3-omni-2b", display_name: "LFM3-Omni-2B",
        model_file: "lfm3-omni-2b/LFM3-Omni-2B-Q4_K_M.gguf",
        mmproj_file: "lfm3-omni-2b/mmproj-LFM3-Omni-2B-Q8_0.gguf",
        alias: "lfm3-omni-2b", context_length: 32768,
        supports_audio: true, supports_video: true, native_video_max_seconds: 20.0, max_video_frames: 8,
        params: "2.2B", notes: "全模态：直接听录音、看带声音的录屏",
    },
    ModelPreset {
        id: "qwen3.5-4b", display_name: "Qwen3.5-4B",
        model_file: "qwen3.5-4b-abliterated/Huihui-Qwen3.5-4B-abliterated.Q4_K_M.gguf",
        mmproj_file: "qwen3.5-4b-abliterated/Huihui-Qwen3.5-4B-abliterated.mmproj-Q8_0.gguf",
        alias: "qwen3.5-4b", context_length: 16384,
        supports_audio: false, supports_video: true, native_video_max_seconds: 0.0, max_video_frames: 6,
        params: "4B", notes: "本地已有，推理快，备用；视频走抽帧",
    },
];

pub fn preset(id: &str) -> Option<&'static ModelPreset> { PRESETS.iter().find(|p| p.id == id) }
pub fn available(s: &AppSettings) -> Vec<&'static ModelPreset> { PRESETS.iter().filter(|p| p.is_available(s)).collect() }
