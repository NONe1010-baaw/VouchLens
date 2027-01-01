use serde::{Deserialize, Serialize};

fn default_note() -> String { String::new() }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind { Image, Audio, Video }
impl AttachmentKind {
    pub fn display(&self) -> &'static str {
        match self { Self::Image => "图片", Self::Audio => "音频", Self::Video => "视频" }
    }
    pub fn from_ext(path: &str) -> Option<Self> {
        let ext = std::path::Path::new(path).extension()?.to_string_lossy().to_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "heic" | "heif" => Some(Self::Image),
            "wav" | "mp3" | "m4a" | "aac" | "flac" | "ogg" | "opus" | "wma" => Some(Self::Audio),
            "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "flv" | "ts" => Some(Self::Video),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Attachment {
    pub id: String,
    pub path: String,
    pub kind: AttachmentKind,
    #[serde(default = "default_note")]
    pub note: String,
}
impl Attachment {
    pub fn new(path: &str, kind: AttachmentKind) -> Self {
        Self { id: crate::models::gen_id(), path: path.to_string(), kind, note: String::new() }
    }
    pub fn file_name(&self) -> String {
        std::path::Path::new(&self.path)
            .file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.clone())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TestCase {
    pub id: String,
    pub title: String,
    pub instruction: String,
    pub expectation: String,
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default)]
    pub checkpoints: Option<Vec<String>>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
}
impl TestCase {
    pub fn new(title: &str, instruction: &str, expectation: &str, attachments: Vec<Attachment>) -> Self {
        let now = now_iso();
        Self {
            id: gen_id(), title: title.to_string(), instruction: instruction.to_string(),
            expectation: expectation.to_string(), attachments, target: None, checkpoints: None,
            created_at: now.clone(), updated_at: now,
        }
    }
    /// 设置监视目标描述（全屏 / 程序窗口），空字符串视为未设置。
    pub fn with_target(mut self, target: &str) -> Self {
        let t = target.trim();
        self.target = if t.is_empty() { None } else { Some(t.to_string()) };
        self
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Verdict { Pass, Fail, Uncertain }
impl Default for Verdict {
    fn default() -> Self { Self::Uncertain }
}
impl Verdict {
    pub fn display(&self) -> &'static str {
        match self { Self::Pass => "通过", Self::Fail => "不通过", Self::Uncertain => "存疑" }
    }
    pub fn as_str(&self) -> &'static str {
        match self { Self::Pass => "pass", Self::Fail => "fail", Self::Uncertain => "uncertain" }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CheckpointVerdict {
    pub id: String,
    pub name: String,
    pub verdict: Verdict,
    pub reason: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    pub confidence: Option<f64>,
    #[serde(default = "one")]
    pub attempts: i64,
    pub raw: Option<String>,
    /// Raw model-reported confidence before any calibration map was applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_confidence: Option<f64>,
    /// True when `confidence` was mapped through a fitted calibration table.
    #[serde(default)]
    pub confidence_calibrated: bool,
}
fn one() -> i64 { 1 }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EvidenceItem {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(rename = "timeSec")]
    pub time_sec: Option<f64>,
    pub path: Option<String>,
    pub detail: Option<String>,
}
impl EvidenceItem {
    pub fn new(kind: &str, label: &str, time_sec: Option<f64>, path: Option<String>, detail: Option<String>) -> Self {
        Self { id: gen_id(), kind: kind.to_string(), label: label.to_string(), time_sec, path, detail }
    }
}

/// 监视阶段信息：哪个模型、监视了什么、采集了多少帧、观察记录在哪。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MonitorInfo {
    #[serde(rename = "modelID")]
    pub model_id: String,
    #[serde(rename = "modelName")]
    pub model_name: String,
    pub target: String,
    #[serde(rename = "frameCount")]
    pub frame_count: usize,
    #[serde(rename = "captureSec")]
    pub capture_sec: f64,
    #[serde(rename = "observationPath")]
    pub observation_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TestRun {
    pub id: String,
    #[serde(rename = "caseID")]
    pub case_id: String,
    #[serde(rename = "caseTitle")]
    pub case_title: String,
    #[serde(rename = "modelID")]
    pub model_id: String,
    #[serde(rename = "modelName")]
    pub model_name: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "durationSec")]
    pub duration_sec: f64,
    pub overall: Verdict,
    pub checkpoints: Vec<CheckpointVerdict>,
    pub evidence: Vec<EvidenceItem>,
    #[serde(rename = "reportPath")]
    pub report_path: Option<String>,
    pub source: Option<String>,
    pub client: Option<String>,
    /// Present when the run used multi-model cross-validation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_validation: Option<CrossValidationSummary>,
    /// Present when the run came from the screen/program monitor flow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MonitorInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ValidationRunSummary {
    #[serde(rename = "modelID")]
    pub model_id: String,
    #[serde(rename = "modelName")]
    pub model_name: String,
    #[serde(rename = "runID")]
    pub run_id: String,
    pub verdict: Verdict,
    pub passed: usize,
    pub failed: usize,
    pub uncertain: usize,
    pub total: usize,
    #[serde(rename = "reportPath")]
    pub report_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CrossValidationSummary {
    pub mode: String,
    pub models: Vec<String>,
    pub agreement: bool,
    pub escalated: bool,
    #[serde(rename = "escalationModel")]
    pub escalation_model: Option<String>,
    pub runs: Vec<ValidationRunSummary>,
}

pub fn overall(verdicts: &[Verdict]) -> Verdict {
    if verdicts.is_empty() { return Verdict::Uncertain; }
    if verdicts.iter().any(|v| *v == Verdict::Fail) { return Verdict::Fail; }
    if verdicts.iter().all(|v| *v == Verdict::Pass) { return Verdict::Pass; }
    Verdict::Uncertain
}

/// 16 字节随机 hex（与 UUID 类似但无需额外依赖）
pub fn gen_id() -> String {
    let a: u64 = fastrand::u64(..);
    let b: u64 = fastrand::u64(..);
    format!("{:016x}{:016x}", a, b)
}

pub fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
pub fn now_local_display() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// 把存储里的 UTC ISO8601 时间显示成本地时区的短格式（YYYY-MM-DD HH:MM）。
/// 存储、MCP/CLI 输出保持原样（UTC）；只在界面显示时换算，避免把 UTC 当本地时间。
pub fn display_local_short(iso: &str) -> String {
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(iso) {
        return dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string();
    }
    let s = iso.trim();
    if s.len() >= 16 && s.is_ascii() { s[..16].replace('T', " ") } else { s.to_string() }
}

impl Default for Attachment {
    fn default() -> Self { Self { id: String::new(), path: String::new(), kind: AttachmentKind::Image, note: String::new() } }
}
impl Default for TestCase {
    fn default() -> Self { Self { id: String::new(), title: String::new(), instruction: String::new(), expectation: String::new(), attachments: Vec::new(), target: None, checkpoints: None, created_at: String::new(), updated_at: String::new() } }
}
impl Default for CheckpointVerdict {
    fn default() -> Self { Self { id: String::new(), name: String::new(), verdict: Verdict::Uncertain, reason: String::new(), evidence: Vec::new(), confidence: None, attempts: 1, raw: None, raw_confidence: None, confidence_calibrated: false } }
}
impl Default for EvidenceItem {
    fn default() -> Self { Self { id: String::new(), kind: String::new(), label: String::new(), time_sec: None, path: None, detail: None } }
}
impl Default for TestRun {
    fn default() -> Self { Self { id: String::new(), case_id: String::new(), case_title: String::new(), model_id: String::new(), model_name: String::new(), started_at: String::new(), duration_sec: 0.0, overall: Verdict::Uncertain, checkpoints: Vec::new(), evidence: Vec::new(), report_path: None, source: None, client: None, cross_validation: None, monitor: None } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_display_converts_utc_to_local_timezone() {
        let iso = "2027-01-01T11:25:35Z";
        let dt = chrono::DateTime::parse_from_rfc3339(iso).unwrap();
        let expected = dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string();
        assert_eq!(display_local_short(iso), expected);
        // 带本地偏移的同一时刻应显示成同样的本地时间
        let local_iso = dt.with_timezone(&chrono::Local).to_rfc3339();
        assert_eq!(display_local_short(&local_iso), expected);
        // 解析失败时回退为原样截断，不 panic
        assert_eq!(display_local_short("2027-01-01T11:25:35"), "2027-01-01 11:25");
        assert_eq!(display_local_short(""), "");
    }

    #[test]
    fn test_case_target_is_optional_and_omitted_when_empty() {
        let tc = TestCase::new("", "", "期望", Vec::new());
        let v = serde_json::to_value(&tc).unwrap();
        assert!(v.get("target").is_none());
        let tc = tc.with_target("全屏（整个屏幕）");
        assert_eq!(tc.target.as_deref(), Some("全屏（整个屏幕）"));
        let back: TestCase = serde_json::from_value(serde_json::to_value(&tc).unwrap()).unwrap();
        assert_eq!(back.target.as_deref(), Some("全屏（整个屏幕）"));
        // 旧数据没有 target 字段也能解析
        let old: TestCase = serde_json::from_str(r#"{"id":"c1","title":"t","expectation":"e"}"#).unwrap();
        assert!(old.target.is_none());
    }
}
