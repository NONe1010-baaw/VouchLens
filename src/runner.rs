use crate::calibration::CalibrationMap;
use crate::catalog::{self, ModelPreset};
use crate::engine::EngineManager;
use crate::llama::{LlamaClient, LlamaError};
use crate::media;
use crate::models::*;
use crate::monitor::{self, MonitorTarget, WatchConfig};
use crate::paths;
use crate::prompts;
use crate::settings::AppSettings;
use crate::validation::{self, ValidationMode, ValidationPolicy};
use crate::verdict;
use crate::whisper::{self, WhisperCLI};
use base64::Engine as _;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const CANCELLED: &str = "__vouchlens_cancelled__";

pub struct PreparedMedia {
    pub parts: Vec<Value>,
    pub evidence: Vec<EvidenceItem>,
    pub summary: String,
}

#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// Optional fitted confidence calibration map.
    pub calibration: Option<CalibrationMap>,
    /// Optional per-request cross-validation policy (None = use settings default).
    pub validation: Option<ValidationPolicy>,
}

impl RunOptions {
    /// Resolve options from persisted settings plus an optional per-request policy override.
    /// Loading a configured-but-invalid calibration file is a hard error (never silently ignore it).
    pub fn resolve(settings: &AppSettings, override_policy: Option<ValidationPolicy>) -> Result<Self, String> {
        let cal_path = settings.calibration_file.trim();
        let calibration = if cal_path.is_empty() {
            None
        } else {
            Some(CalibrationMap::load(&crate::paths::expand(cal_path))?)
        };
        let mut validation = match override_policy {
            Some(p) => if p.mode == ValidationMode::Off { None } else { Some(p) },
            None => if settings.cross_validation.mode == ValidationMode::Off { None } else { Some(settings.cross_validation.clone()) },
        };
        if let Some(p) = &validation {
            if p.mode != ValidationMode::Off && p.vote_models("").is_empty() {
                // Empty models is allowed only when a primary model fallback is supplied at execution time.
                validation = Some(p.clone());
            }
        }
        Ok(Self { calibration, validation })
    }
}

/// Backwards-compatible entry point: uses persisted settings for calibration/validation.
pub fn run_case(settings: &AppSettings, engine: &EngineManager, tc: &TestCase, model_id: &str,
                run_id: &str, source: &str, client: Option<&str>,
                cancel: Option<&AtomicBool>, progress: &mut dyn FnMut(&str)) -> Result<TestRun, String> {
    let opts = RunOptions::resolve(settings, None)?;
    run_case_with_options(settings, engine, tc, model_id, run_id, source, client, cancel, progress, &opts)
}

/// 判定时最多送给主力模型的关键帧张数（主力模型上下文 16k，太多帧会挤爆上下文/变慢）。
pub const MAX_JUDGE_FRAMES: usize = 6;

/// 监视判定流程的阶段（供界面与协调器展示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchStage {
    Capturing,
    Observing,
    Judging,
    Titling,
}

impl WatchStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Capturing => "capturing",
            Self::Observing => "observing",
            Self::Judging => "judging",
            Self::Titling => "titling",
        }
    }
}

/// 一次监视判定的参数：监视目标 + 采样节奏与上限。
#[derive(Debug, Clone)]
pub struct WatchRequest {
    pub target: MonitorTarget,
    pub interval: Duration,
    pub max_frames: usize,
    pub max_duration: Duration,
}

/// 从 total 帧里均匀挑出最多 max_n 个关键帧下标（必含首帧与末帧，保持时间顺序）。
pub fn select_keyframes(total: usize, max_n: usize) -> Vec<usize> {
    if total == 0 || max_n == 0 { return Vec::new(); }
    if total <= max_n { return (0..total).collect(); }
    let n = max_n.max(2);
    let mut idx: Vec<usize> = Vec::new();
    for i in 0..n {
        let k = ((i as f64) * ((total - 1) as f64) / ((n - 1) as f64)).round() as usize;
        if idx.last() != Some(&k) { idx.push(k.min(total - 1)); }
    }
    idx
}

/// 对一个检查点调用当前引擎里的模型做判定（含重试与引擎异常重启一次）。
#[allow(clippy::too_many_arguments)]
fn judge_point(llama: &LlamaClient, engine: &EngineManager, preset: &'static ModelPreset,
               settings: &AppSettings, template_kwargs: &Option<Value>, opts: &RunOptions,
               engine_restarts_left: &mut i32, base_messages: &Value,
               cancel: Option<&AtomicBool>, progress: &mut dyn FnMut(&str)) -> Result<CheckpointVerdict, String> {
    let mut attempts = 0i32;
    let mut parsed: Option<verdict::ParsedVerdict> = None;
    let mut last_raw = String::new();
    let mut messages = base_messages.clone();
    while attempts < 2 {
        if is_cancelled(cancel) { return Err(CANCELLED.into()); }
        attempts += 1;
        let raw = match llama.chat(messages.clone(), 420, settings.temperature, template_kwargs.clone(), Duration::from_secs(900)) {
            Ok(r) => r,
            Err(LlamaError::Http(code, _)) if code >= 500 && *engine_restarts_left > 0 => {
                *engine_restarts_left -= 1;
                progress(&format!("模型引擎异常（HTTP {}），正在重启引擎后重试…", code));
                engine.stop();
                std::thread::sleep(Duration::from_millis(800));
                engine.ensure_running(preset, settings, progress)?;
                attempts -= 1;
                messages = base_messages.clone();
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        last_raw = raw.clone();
        if let Some(p) = verdict::parse(&raw) { parsed = Some(p); break; }
        let mut retry_msgs = base_messages.as_array().cloned().unwrap_or_default();
        retry_msgs.push(json!({"role": "assistant", "content": raw}));
        retry_msgs.push(json!({"role": "user", "content": prompts::RETRY_SUFFIX}));
        messages = Value::Array(retry_msgs);
    }
    if let Some(p) = parsed {
        let raw_conf = p.confidence;
        let (confidence, raw_confidence, confidence_calibrated) = match (&opts.calibration, raw_conf) {
            (Some(map), Some(c)) => (Some(map.apply(c)), Some(c), true),
            _ => (raw_conf, None, false),
        };
        Ok(CheckpointVerdict {
            id: gen_id(), name: String::new(), verdict: p.verdict, reason: p.reason,
            evidence: p.evidence, confidence, attempts: attempts as i64, raw: Some(last_raw),
            raw_confidence, confidence_calibrated,
        })
    } else {
        Ok(CheckpointVerdict {
            id: gen_id(), name: String::new(), verdict: Verdict::Uncertain,
            reason: "模型输出无法解析为判定 JSON，已标存疑待人工复核".into(),
            evidence: Vec::new(), confidence: None, attempts: attempts as i64, raw: Some(last_raw),
            raw_confidence: None, confidence_calibrated: false,
        })
    }
}

/// 让当前已加载的模型根据监视目标/期望结果总结一个短标题（只在用例原本没有标题时调用）。
fn auto_title(llama: &LlamaClient, template_kwargs: &Option<Value>, tc: &TestCase) -> String {
    let messages = json!([
        {"role": "system", "content": prompts::TITLE_SYSTEM},
        {"role": "user", "content": prompts::title_user_text(tc)}
    ]);
    if let Ok(raw) = llama.chat(messages, 64, 0.0, template_kwargs.clone(), Duration::from_secs(120)) {
        let t = verdict::clean_title(&raw);
        if verdict::title_looks_valid(&t) { return t; }
    }
    verdict::fallback_title(tc)
}

pub fn run_case_with_options(settings: &AppSettings, engine: &EngineManager, tc: &TestCase, model_id: &str,
                run_id: &str, source: &str, client: Option<&str>,
                cancel: Option<&AtomicBool>, progress: &mut dyn FnMut(&str),
                opts: &RunOptions) -> Result<TestRun, String> {
    if let Some(policy) = opts.validation.as_ref() {
        if policy.mode != ValidationMode::Off {
            let vote_models = policy.vote_models(model_id);
            if !vote_models.is_empty() {
                return run_multi(settings, engine, tc, model_id, run_id, source, client, cancel, progress, opts, policy, &vote_models);
            }
        }
    }
    run_single(settings, engine, tc, model_id, run_id, source, client, cancel, progress, opts)
}

fn preset_available(settings: &AppSettings, model_id: &str) -> Result<&'static ModelPreset, String> {
    let preset = catalog::preset(model_id).ok_or_else(|| format!("未知模型：{}", model_id))?;
    if !preset.is_available(settings) {
        return Err(format!("模型「{}」的文件还没下载完整（需要 {} 与 {}）", preset.display_name, preset.model_file, preset.mmproj_file));
    }
    Ok(preset)
}

fn run_single(settings: &AppSettings, engine: &EngineManager, tc: &TestCase, model_id: &str,
              run_id: &str, source: &str, client: Option<&str>,
              cancel: Option<&AtomicBool>, progress: &mut dyn FnMut(&str),
              opts: &RunOptions) -> Result<TestRun, String> {
    let started = Instant::now();
    let started_iso = now_iso();
    let preset = preset_available(settings, model_id)?;
    if is_cancelled(cancel) { return Err(CANCELLED.into()); }

    let run_dir = paths::runs_dir().join(run_id);
    let evidence_dir = run_dir.join("evidence");
    std::fs::create_dir_all(&evidence_dir).map_err(|e| e.to_string())?;

    progress("整理证据（图片 / 音频 / 视频）…");
    let prepared = prepare_media(tc, preset, settings, &evidence_dir, progress)?;
    if is_cancelled(cancel) { return Err(CANCELLED.into()); }

    engine.ensure_running(preset, settings, progress)?;
    if is_cancelled(cancel) { return Err(CANCELLED.into()); }

    let points = crate::checkpoint::checkpoints_for(tc);
    let llama = LlamaClient::new(settings.port);
    let template_kwargs: Option<Value> = if preset.requires_thinking_off() { Some(json!({"enable_thinking": false})) } else { None };
    let mut cps: Vec<CheckpointVerdict> = Vec::new();
    let mut engine_restarts_left = 1i32;

    for (idx, point) in points.iter().enumerate() {
        if is_cancelled(cancel) { return Err(CANCELLED.into()); }
        let short: String = point.chars().take(24).collect();
        progress(&format!("模型判定中（{}/{}）：{}", idx + 1, points.len(), short));
        let user_text = prompts::user_text(tc, point, idx, points.len(), &prepared.summary);
        let mut content_parts = vec![LlamaClient::text_part(&user_text)];
        content_parts.extend(prepared.parts.iter().cloned());
        let base_messages = json!([
            {"role": "system", "content": prompts::SYSTEM},
            {"role": "user", "content": content_parts}
        ]);
        let mut cp = judge_point(&llama, engine, preset, settings, &template_kwargs, opts,
                                 &mut engine_restarts_left, &base_messages, cancel, progress)?;
        cp.name = point.clone();
        cps.push(cp);
    }

    // 标题自动总结：只在用户没填标题时生成，已有标题不覆盖
    let title = if tc.title.trim().is_empty() {
        progress("正在总结标题…");
        auto_title(&llama, &template_kwargs, tc)
    } else { tc.title.clone() };

    let overall = overall_verdict(&cps);
    let mut run = TestRun {
        id: run_id.to_string(), case_id: tc.id.clone(), case_title: title,
        model_id: preset.id.to_string(), model_name: preset.display_name.to_string(),
        started_at: started_iso, duration_sec: started.elapsed().as_secs_f64(),
        overall, checkpoints: cps, evidence: prepared.evidence.clone(),
        report_path: None, source: Some(source.to_string()), client: client.map(String::from),
        cross_validation: None, monitor: None,
    };
    let report_path = write_report(&run, tc, &run_dir);
    run.report_path = report_path;
    run.duration_sec = started.elapsed().as_secs_f64();
    progress(&format!("完成：{}", overall.display()));
    Ok(run)
}

/// 监视判定主流程（两阶段，单引擎单模型切换）：
/// 1) 监视采集：按节奏抓下原始帧（不加载模型）；
/// 2) 观察：加载全模态小模型（<4B，LFM3-Omni-2B）观看全部帧，产出观察记录（仅作时间线参考）；
/// 3) 判定：切到主力模型（Qwen3-VL-4B），把原始关键帧图片 + 观察记录 + 期望结果一起送入，逐检查点判定；
/// 4) 标题：标题为空时由主力模型顺手总结。
#[allow(clippy::too_many_arguments)]
pub fn run_watch_case(settings: &AppSettings, engine: &EngineManager, tc: &TestCase, req: &WatchRequest,
                      run_id: &str, source: &str, client: Option<&str>,
                      cancel: Option<&AtomicBool>, stop_early: Option<&AtomicBool>,
                      progress: &mut dyn FnMut(&str), stage: &mut dyn FnMut(WatchStage),
                      opts: &RunOptions) -> Result<TestRun, String> {
    let started = Instant::now();
    let started_iso = now_iso();
    let omni = catalog::monitor_model();
    let main = catalog::main_model();
    for p in [omni, main] {
        if !p.is_available(settings) {
            return Err(format!("模型「{}」的文件还没下载完整（需要 {} 与 {}）", p.display_name, p.model_file, p.mmproj_file));
        }
    }
    if is_cancelled(cancel) { return Err(CANCELLED.into()); }

    let run_dir = paths::runs_dir().join(run_id);
    let evidence_dir = run_dir.join("evidence");
    let frames_dir = evidence_dir.join("watch");
    std::fs::create_dir_all(&frames_dir).map_err(|e| e.to_string())?;

    // ===== 阶段 1：监视采集（不加载模型，只按节奏抓帧） =====
    stage(WatchStage::Capturing);
    progress(&format!("准备监视：{}", req.target.label()));
    let cfg = WatchConfig {
        target: req.target.clone(), out_dir: frames_dir.clone(),
        interval: req.interval, max_frames: req.max_frames, max_duration: req.max_duration,
        max_edge: settings.max_image_edge,
        ffmpeg: settings.resolved_ffmpeg(), ffprobe: settings.resolved_ffprobe(),
    };
    let watch = match monitor::watch_frames(&cfg, stop_early, cancel, progress) {
        Ok(w) => w,
        Err(e) => {
            if e == CANCELLED { return Err(e); }
            if cfg!(target_os = "macos") && e.contains("屏幕捕获失败") {
                return Err(format!("{}。macOS 需要在「系统设置 → 隐私与安全性 → 屏幕录制」中允许 VouchLens 后重试", e));
            }
            return Err(e);
        }
    };
    if is_cancelled(cancel) { return Err(CANCELLED.into()); }
    let frames = watch.frames;
    let capture_sec = started.elapsed().as_secs_f64();
    if frames.is_empty() { return Err("没有采集到任何画面".into()); }

    // ===== 阶段 2：加载全模态小模型（LFM3-Omni-2B）观看全部画面，产出观察记录 =====
    stage(WatchStage::Observing);
    progress(&format!("切换监视模型（{}）整理观察记录…", omni.display_name));
    engine.ensure_running(omni, settings, progress)?;
    if is_cancelled(cancel) { return Err(CANCELLED.into()); }
    let omni_kwargs: Option<Value> = if omni.requires_thinking_off() { Some(json!({"enable_thinking": false})) } else { None };
    let llama = LlamaClient::new(settings.port);
    let frame_lines: Vec<String> = frames.iter().map(|f| format!(
        "- {}：第 {} 帧，t={:.1} 秒，{}x{}", f.label(), f.index, f.elapsed_ms as f64 / 1000.0, f.width, f.height)).collect();
    let mut observe_parts = vec![LlamaClient::text_part(&prompts::observe_user_text(&req.target.label(), tc, &frame_lines))];
    for f in &frames {
        let bytes = std::fs::read(&f.path).map_err(|e| format!("读取监视帧失败：{}", e))?;
        observe_parts.push(LlamaClient::image_part(&media::image_data_url(&bytes)));
    }
    progress(&format!("监视模型正在观看 {} 帧画面…", frames.len()));
    let observe_base = json!([
        {"role": "system", "content": prompts::OBSERVE_SYSTEM},
        {"role": "user", "content": observe_parts}
    ]);
    let mut observation = String::new();
    let mut observe_err = String::new();
    for attempt in 0..2 {
        if is_cancelled(cancel) { return Err(CANCELLED.into()); }
        match llama.chat(observe_base.clone(), 640, 0.0, omni_kwargs.clone(), Duration::from_secs(900)) {
            Ok(raw) => {
                let t = raw.trim().to_string();
                if !t.is_empty() { observation = t; break; }
                observe_err = "监视模型没有输出内容".into();
            }
            Err(e) => {
                observe_err = e.to_string();
                if attempt == 0 { progress("监视模型调用失败，重试一次…"); std::thread::sleep(Duration::from_millis(600)); }
            }
        }
    }
    if observation.is_empty() {
        return Err(format!("监视模型未能整理出画面信息：{}", observe_err));
    }
    let obs_path = run_dir.join("observation.md");
    let obs_doc = format!(
        "# 监视观察记录（辅助参考）\n\n- 监视目标：{}\n- 监视模型：{} (`{}`)\n- 采集帧数：{}（监视 {:.1} 秒）\n- 说明：本记录由小模型观看画面后整理，仅作时间线参考；判定以原始画面为准\n\n---\n\n{}\n",
        req.target.label(), omni.display_name, omni.id, frames.len(), capture_sec, observation);
    let _ = std::fs::write(&obs_path, obs_doc);

    // ===== 阶段 3：切到主力模型，用原始关键帧 + 观察记录 + 期望结果逐检查点判定 =====
    stage(WatchStage::Judging);
    progress(&format!("监视结束，切换主力模型（{}）判定…", main.display_name));
    engine.ensure_running(main, settings, progress)?;
    if is_cancelled(cancel) { return Err(CANCELLED.into()); }
    let main_kwargs: Option<Value> = if main.requires_thinking_off() { Some(json!({"enable_thinking": false})) } else { None };

    let key_idx = select_keyframes(frames.len(), MAX_JUDGE_FRAMES);
    let mut judge_parts: Vec<Value> = Vec::new();
    let mut key_lines: Vec<String> = Vec::new();
    let mut evidence: Vec<EvidenceItem> = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        evidence.push(EvidenceItem::new("frame", &format!("{}（监视帧）", f.label()), Some(f.elapsed_ms as f64 / 1000.0),
                                         Some(f.path.clone()), Some(format!("{}x{}", f.width, f.height))));
        if !key_idx.contains(&i) { continue; }
        let bytes = std::fs::read(&f.path).map_err(|e| format!("读取监视帧失败：{}", e))?;
        judge_parts.push(LlamaClient::image_part(&media::image_data_url(&bytes)));
        key_lines.push(format!("- {}：第 {} 帧画面（t={:.1} 秒，{}x{}）", f.label(), f.index, f.elapsed_ms as f64 / 1000.0, f.width, f.height));
    }
    let mut summary_lines: Vec<String> = Vec::new();
    summary_lines.push("下面是按时间先后排列的屏幕监视关键帧图片（与画面顺序一一对应）：".into());
    summary_lines.extend(key_lines);
    if frames.len() > key_idx.len() {
        summary_lines.push(format!("（共采集 {} 帧，上面是其中的关键帧；完整帧都保留在证据和报告里）", frames.len()));
    }
    summary_lines.push(String::new());
    summary_lines.push(format!("【监视观察记录（{} 生成，仅作时间线参考）】\n{}", omni.display_name, observation));
    summary_lines.push(String::new());
    summary_lines.push("注意：观察记录是监视模型的转述，可能有识别错误；判定必须以原始画面为准，观察记录只作补充。".into());
    summary_lines.push(String::new());
    let marks: Vec<String> = key_idx.iter().map(|i| frames[*i].label()).collect();
    summary_lines.push(format!("证据标识一览：{}、监视观察记录", marks.join("、")));
    let evidence_summary = summary_lines.join("\n");
    // 观察记录作为证据项保留（报告里以文字块展示，便于回查）
    evidence.push(EvidenceItem::new("observation", &format!("监视观察记录（{}）", omni.display_name), None,
                                     Some(obs_path.to_string_lossy().into_owned()), Some(observation.clone())));

    let points = crate::checkpoint::checkpoints_for(tc);
    let mut cps: Vec<CheckpointVerdict> = Vec::new();
    let mut engine_restarts_left = 1i32;
    for (idx, point) in points.iter().enumerate() {
        if is_cancelled(cancel) { return Err(CANCELLED.into()); }
        let short: String = point.chars().take(24).collect();
        progress(&format!("主力模型判定中（{}/{}）：{}", idx + 1, points.len(), short));
        let user_text = prompts::user_text(tc, point, idx, points.len(), &evidence_summary);
        let mut content_parts = vec![LlamaClient::text_part(&user_text)];
        content_parts.extend(judge_parts.iter().cloned());
        let base_messages = json!([
            {"role": "system", "content": prompts::SYSTEM},
            {"role": "user", "content": content_parts}
        ]);
        let mut cp = judge_point(&llama, engine, main, settings, &main_kwargs, opts,
                                 &mut engine_restarts_left, &base_messages, cancel, progress)?;
        cp.name = point.clone();
        cps.push(cp);
    }

    // ===== 阶段 4：自动总结标题（仅标题为空时） =====
    stage(WatchStage::Titling);
    let overall = overall_verdict(&cps);
    let title = if tc.title.trim().is_empty() {
        progress("正在总结标题…");
        auto_title(&llama, &main_kwargs, tc)
    } else { tc.title.clone() };

    let mut run = TestRun {
        id: run_id.to_string(), case_id: tc.id.clone(), case_title: title,
        model_id: main.id.to_string(), model_name: main.display_name.to_string(),
        started_at: started_iso, duration_sec: started.elapsed().as_secs_f64(),
        overall, checkpoints: cps, evidence,
        report_path: None, source: Some(source.to_string()), client: client.map(String::from),
        cross_validation: None,
        monitor: Some(MonitorInfo {
            model_id: omni.id.to_string(), model_name: omni.display_name.to_string(),
            target: req.target.label(), frame_count: frames.len(), capture_sec,
            observation_path: Some(obs_path.to_string_lossy().into_owned()),
        }),
    };
    let report_path = write_report(&run, tc, &run_dir);
    run.report_path = report_path;
    run.duration_sec = started.elapsed().as_secs_f64();
    progress(&format!("完成：{}", overall.display()));
    Ok(run)
}

fn final_from(base: &TestRun, run_id: &str, model_id: &str, model_name: &str, overall: Verdict,
              checkpoints: Vec<CheckpointVerdict>, started_at: &str) -> TestRun {
    TestRun {
        id: run_id.to_string(),
        case_id: base.case_id.clone(),
        case_title: base.case_title.clone(),
        model_id: model_id.to_string(),
        model_name: model_name.to_string(),
        started_at: started_at.to_string(),
        duration_sec: 0.0,
        overall,
        checkpoints,
        evidence: base.evidence.clone(),
        report_path: None,
        source: base.source.clone(),
        client: base.client.clone(),
        cross_validation: None,
        monitor: base.monitor.clone(),
    }
}

fn model_names_joined(runs: &[TestRun]) -> String {
    let names: Vec<String> = runs.iter().map(|r| r.model_name.clone()).collect();
    names.join(" + ")
}

fn merge_disagreement_uncertain(runs: &[TestRun]) -> (Verdict, Vec<CheckpointVerdict>) {
    let max_len = runs.iter().map(|r| r.checkpoints.len()).max().unwrap_or(0);
    let mut cps = Vec::new();
    for idx in 0..max_len {
        let present: Vec<(&TestRun, &CheckpointVerdict)> = runs.iter()
            .filter_map(|r| r.checkpoints.get(idx).map(|c| (r, c))).collect();
        let name = present.first().map(|(_, c)| c.name.clone()).unwrap_or_else(|| format!("检查点 {}", idx + 1));
        let mut reason_parts: Vec<String> = Vec::new();
        let mut evidence: Vec<String> = Vec::new();
        for (r, c) in &present {
            reason_parts.push(format!("[{}] {}", r.model_name, c.reason));
            for e in &c.evidence { if !evidence.contains(e) { evidence.push(e.clone()); } }
        }
        reason_parts.push("模型之间存在分歧，且未配置可用的升级模型，按存疑处理".into());
        cps.push(CheckpointVerdict {
            id: gen_id(), name, verdict: Verdict::Uncertain, reason: reason_parts.join("；"),
            evidence, confidence: None, attempts: present.iter().map(|(_, c)| c.attempts).max().unwrap_or(1),
            raw: None, raw_confidence: None, confidence_calibrated: false,
        });
    }
    (Verdict::Uncertain, cps)
}

fn run_multi(settings: &AppSettings, engine: &EngineManager, tc: &TestCase, _primary_model: &str,
             run_id: &str, source: &str, client: Option<&str>,
             cancel: Option<&AtomicBool>, progress: &mut dyn FnMut(&str),
             opts: &RunOptions, policy: &ValidationPolicy, vote_models: &[String]) -> Result<TestRun, String> {
    let started = Instant::now();
    let started_iso = now_iso();
    // Validate all configured models before spending time on inference.
    for mid in vote_models { preset_available(settings, mid)?; }
    if let Some(esc) = &policy.escalation_model {
        if policy.mode == ValidationMode::EscalateOnDisagreement { preset_available(settings, esc)?; }
    }

    let mut sub_opts = opts.clone();
    sub_opts.validation = None;
    let mut sub_runs: Vec<TestRun> = Vec::new();
    for (i, mid) in vote_models.iter().enumerate() {
        if is_cancelled(cancel) { return Err(CANCELLED.into()); }
        let display = catalog::preset(mid).map(|p| p.display_name).unwrap_or(mid.as_str());
        progress(&format!("交叉验证：模型 {}/{}（{}）判定中…", i + 1, vote_models.len(), display));
        let sub_id = format!("{}-{}", run_id, mid);
        let run = run_single(settings, engine, tc, mid, &sub_id, source, client, cancel, progress, &sub_opts)?;
        sub_runs.push(run);
    }
    let base_verdicts: Vec<Verdict> = sub_runs.iter().map(|r| r.overall).collect();
    let agreement = validation::all_agree(&base_verdicts);

    let mut final_run: TestRun;
    let summary: CrossValidationSummary;

    match policy.mode {
        ValidationMode::RequireAll => {
            let (overall, cps) = validation::merge_require_all(&sub_runs);
            let base = &sub_runs[0];
            final_run = final_from(base, run_id, &base.model_id, &model_names_joined(&sub_runs), overall, cps, &started_iso);
            summary = validation::summarize_runs(policy, &sub_runs, agreement, false);
        }
        ValidationMode::EscalateOnDisagreement => {
            if agreement {
                let base = &sub_runs[0];
                final_run = final_from(base, run_id, &base.model_id, &model_names_joined(&sub_runs),
                                       base.overall, base.checkpoints.clone(), &started_iso);
                summary = validation::summarize_runs(policy, &sub_runs, true, false);
            } else if let Some(esc_id) = policy.escalation_model.as_ref().filter(|s| !s.trim().is_empty()) {
                if is_cancelled(cancel) { return Err(CANCELLED.into()); }
                let display = catalog::preset(esc_id).map(|p| p.display_name).unwrap_or(esc_id.as_str());
                progress(&format!("交叉验证出现分歧，升级模型（{}）裁决…", display));
                let sub_id = format!("{}-escalate-{}", run_id, esc_id);
                let esc_run = run_single(settings, engine, tc, esc_id, &sub_id, source, client, cancel, progress, &sub_opts)?;
                let mut all_runs = sub_runs.clone();
                all_runs.push(esc_run.clone());
                final_run = final_from(&esc_run, run_id, &esc_run.model_id,
                                       &format!("{}（升级裁决）", esc_run.model_name),
                                       esc_run.overall, esc_run.checkpoints.clone(), &started_iso);
                summary = validation::summarize_runs(policy, &all_runs, false, true);
            } else {
                let (overall, cps) = merge_disagreement_uncertain(&sub_runs);
                let base = &sub_runs[0];
                final_run = final_from(base, run_id, &base.model_id, &model_names_joined(&sub_runs), overall, cps, &started_iso);
                summary = validation::summarize_runs(policy, &sub_runs, false, false);
            }
        }
        ValidationMode::Off => unreachable!("off policy should not reach run_multi"),
    }
    final_run.cross_validation = Some(summary);
    final_run.duration_sec = started.elapsed().as_secs_f64();
    let dir = paths::runs_dir().join(run_id);
    final_run.report_path = write_report(&final_run, tc, &dir);
    final_run.duration_sec = started.elapsed().as_secs_f64();
    progress(&format!("完成：{}", final_run.overall.display()));
    Ok(final_run)
}

fn is_cancelled(c: Option<&AtomicBool>) -> bool { c.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) }

fn overall_verdict(cps: &[CheckpointVerdict]) -> Verdict {
    overall(&cps.iter().map(|c| c.verdict).collect::<Vec<_>>())
}

fn prepare_media(tc: &TestCase, preset: &ModelPreset, settings: &AppSettings,
                 evidence_dir: &std::path::Path, progress: &mut dyn FnMut(&str)) -> Result<PreparedMedia, String> {
    let ffmpeg = settings.resolved_ffmpeg();
    let ffprobe = settings.resolved_ffprobe();
    let whisper = WhisperCLI::from_settings(settings);
    let mut parts: Vec<Value> = Vec::new();
    let mut evidence: Vec<EvidenceItem> = Vec::new();
    let mut summary_lines: Vec<String> = Vec::new();
    let mut img_index = 0; let mut audio_index = 0; let mut video_index = 0; let mut frame_index = 0;

    // 图片
    for a in tc.attachments.iter().filter(|a| a.kind == AttachmentKind::Image) {
        match media::prepare_image(&a.path, settings.max_image_edge, &ffmpeg, &ffprobe) {
            Ok((jpeg, w, h)) => {
                img_index += 1;
                let label = format!("图{}", img_index);
                let copy = evidence_dir.join(format!("img_{:02}.jpg", img_index));
                let _ = std::fs::write(&copy, &jpeg);
                parts.push(LlamaClient::image_part(&media::image_data_url(&jpeg)));
                evidence.push(EvidenceItem::new("image", &format!("{}（{}）", label, a.file_name()),
                                                None, Some(a.path.clone()), Some(format!("{}x{}", w, h))));
                summary_lines.push(format!("- {}：附件「{}」，{}x{}（已缩放到长边≤{}）", label, a.file_name(), w, h, settings.max_image_edge));
            }
            Err(e) => summary_lines.push(format!("- 图片「{}」读取失败：{}", a.file_name(), e)),
        }
    }

    // 音频
    for a in tc.attachments.iter().filter(|a| a.kind == AttachmentKind::Audio) {
        audio_index += 1;
        let label = format!("音频{}", audio_index);
        match media::wav16k_mono(&a.path, &ffmpeg) {
            Ok(wav) => {
                let dur = media::media_duration(&wav.to_string_lossy(), &ffprobe);
                let mut desc = format!("- {}：附件「{}」，时长 {:.1} 秒", label, a.file_name(), dur);
                if preset.supports_audio {
                    match std::fs::read(&wav) {
                        Ok(data) => {
                            parts.push(LlamaClient::audio_part(&base64::engine::general_purpose::STANDARD.encode(&data)));
                            desc.push_str("，已把音频直接输入模型");
                            evidence.push(EvidenceItem::new("audio", &format!("{}（{}）", label, a.file_name()),
                                                            None, Some(a.path.clone()), Some(format!("{:.1} 秒", dur))));
                        }
                        Err(e) => desc.push_str(&format!("，读取 WAV 失败：{}", e)),
                    }
                } else {
                    desc.push_str("（当前模型不能直听，改用语音转写）");
                }
                summary_lines.push(desc);
                if whisper.is_available() {
                    if let Ok(segs) = whisper.transcribe(&wav, "auto") {
                        if !segs.is_empty() {
                            let text = whisper::format_segments(&segs);
                            evidence.push(EvidenceItem::new("transcript", &format!("{} 转写（whisper）", label),
                                                            None, None, Some(text.clone())));
                            summary_lines.push(format!("{} 语音转写：\n{}", label, text));
                        }
                    }
                }
                if !preset.supports_audio && !whisper.is_available() {
                    summary_lines.push(format!("{} 当前模型不支持音频且本地转写不可用，无法获取音频内容。", label));
                }
                let _ = std::fs::remove_file(&wav);
            }
            Err(e) => summary_lines.push(format!("- {}「{}」处理失败：{}", label, a.file_name(), e)),
        }
    }

    // 视频
    for a in tc.attachments.iter().filter(|a| a.kind == AttachmentKind::Video) {
        video_index += 1;
        let label = format!("视频{}", video_index);
        match media::video_info(&a.path, &ffprobe) {
            Ok(info) => {
                let mut desc = format!("- {}：附件「{}」，时长 {:.1} 秒，{}x{}", label, a.file_name(), info.duration_sec, info.width, info.height);
                // 音轨转写：所有模型都用得上
                if whisper.is_available() {
                    if let Ok(wav) = media::wav16k_mono(&a.path, &ffmpeg) {
                        if let Ok(segs) = whisper.transcribe(&wav, "auto") {
                            if !segs.is_empty() {
                                let text = whisper::format_segments(&segs);
                                evidence.push(EvidenceItem::new("transcript", &format!("{} 音轨转写（whisper）", label),
                                                                None, None, Some(text.clone())));
                                summary_lines.push(format!("{} 音轨转写：\n{}", label, text));
                            }
                        }
                        let _ = std::fs::remove_file(&wav);
                    }
                }
                let can_native_video = preset.supports_video && preset.native_video_max_seconds > 0.0
                    && info.duration_sec > 0.0 && info.duration_sec <= preset.native_video_max_seconds;
                if can_native_video {
                    match media::ensure_mp4(&a.path, &ffmpeg).and_then(|mp4| std::fs::read(&mp4).map_err(|e| e.to_string())) {
                        Ok(data) => {
                            let url = format!("data:video/mp4;base64,{}", base64::engine::general_purpose::STANDARD.encode(&data));
                            parts.push(LlamaClient::video_part(&url));
                            desc.push_str(&format!("，已把视频直接输入模型（{}）", if preset.supports_audio { "含声音" } else { "画面" }));
                            evidence.push(EvidenceItem::new("video", &format!("{}（{}）", label, a.file_name()),
                                                            None, Some(a.path.clone()), Some(format!("{:.1} 秒，直喂", info.duration_sec))));
                        }
                        Err(e) => desc.push_str(&format!("，视频直喂准备失败：{}", e)),
                    }
                } else {
                    progress(&format!("抽取{}关键帧…", label));
                    let frames_dir = evidence_dir.join(format!("frames_v{}", video_index));
                    let max_frames = settings.max_frames.min(preset.max_video_frames).max(1);
                    match media::extract_frames(&a.path, max_frames, media::MAX_VIDEO_FRAME_EDGE, &ffmpeg, &ffprobe, &frames_dir) {
                        Ok(frames) if !frames.is_empty() => {
                            desc.push_str(&format!("，已抽取 {} 帧画面", frames.len()));
                            for f in frames {
                                match media::prepare_image(&f.path, settings.max_image_edge, &ffmpeg, &ffprobe) {
                                    Ok((jpeg, w, h)) => {
                                        frame_index += 1;
                                        let m = (f.time_sec / 60.0).floor() as i64;
                                        let s = f.time_sec - m as f64 * 60.0;
                                        let frame_label = format!("帧{}@{:02}:{:04.1}", frame_index, m, s);
                                        parts.push(LlamaClient::image_part(&media::image_data_url(&jpeg)));
                                        evidence.push(EvidenceItem::new("frame", &format!("{}（{}）", frame_label, label),
                                                                        Some(f.time_sec), Some(f.path.clone()), Some(format!("{}x{}", w, h))));
                                        summary_lines.push(format!("- {}：{} 的第 {:.1} 秒画面", frame_label, label, f.time_sec));
                                    }
                                    Err(e) => summary_lines.push(format!("- 帧读取失败：{}", e)),
                                }
                            }
                        }
                        Ok(_) => desc.push_str("，抽帧失败"),
                        Err(e) => desc.push_str(&format!("，抽帧失败：{}", e)),
                    }
                }
                summary_lines.push(desc);
            }
            Err(e) => summary_lines.push(format!("- {}「{}」处理失败：{}", label, a.file_name(), e)),
        }
    }

    if summary_lines.is_empty() {
        summary_lines.push("（本次没有图片/音频/视频附件，只根据文字描述判定；若证据不足请判 uncertain）".into());
    }
    if !evidence.is_empty() {
        summary_lines.push(String::new());
        let marks: Vec<String> = evidence.iter().map(|ev| {
            if ev.kind == "frame" || ev.kind == "image" {
                return ev.label.split('@').next().unwrap_or(&ev.label).split('（').next().unwrap_or(&ev.label).to_string();
            }
            if ev.kind == "transcript" { "音频转写[时:分-时:分]".into() } else { ev.label.clone() }
        }).collect();
        summary_lines.push(format!("证据标识一览：{}", marks.join("、")));
    }
    Ok(PreparedMedia { parts, evidence, summary: summary_lines.join("\n") })
}

pub fn write_report(run: &TestRun, tc: &TestCase, dir: &std::path::Path) -> Option<String> {
    std::fs::create_dir_all(dir).ok()?;
    let url = dir.join("report.md");
    let started_disp = chrono::DateTime::parse_from_rfc3339(&run.started_at)
        .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|_| run.started_at.clone());
    let mut md: Vec<String> = Vec::new();
    let title = if run.case_title.trim().is_empty() { "（未命名）" } else { &run.case_title };
    md.push(format!("# VouchLens 测试报告：{}", title));
    md.push(String::new());
    md.push(format!("- 时间：{}", started_disp));
    md.push(format!("- 模型：{} (`{}`)", run.model_name, run.model_id));
    if let Some(m) = &run.monitor {
        md.push(format!("- 监视模型：{} (`{}`)", m.model_name, m.model_id));
        md.push(format!("- 监视目标：{}", m.target));
        md.push(format!("- 采集画面：{} 帧（监视 {:.1} 秒）{}", m.frame_count, m.capture_sec,
                        m.observation_path.as_ref().map(|p| format!("，观察记录：`{}`", p)).unwrap_or_default()));
    }
    md.push(format!("- 耗时：{:.1} 秒", run.duration_sec));
    md.push(format!("- **总判定：{}**", run.overall.display()));
    md.push(String::new());
    if !tc.instruction.trim().is_empty() {
        md.push("## 操作步骤/说明".into()); md.push(String::new()); md.push(tc.instruction.clone()); md.push(String::new());
    }
    md.push("## 期望结果".into()); md.push(String::new()); md.push(tc.expectation.clone()); md.push(String::new());
    md.push("## 检查点判定".into()); md.push(String::new());
    md.push("| # | 检查点 | 判定 | 置信度 | 理由 | 证据 |".into());
    md.push("|---|---|---|---|---|---|".into());
    for (i, cp) in run.checkpoints.iter().enumerate() {
        let conf = cp.confidence.map(|c| format!("{:.2}", c)).unwrap_or_else(|| "-".into());
        let clean = |s: &str| s.replace('|', "/").replace('\n', " ");
        md.push(format!("| {} | {} | {} | {} | {} | {} |", i + 1, clean(&cp.name), cp.verdict.display(), conf,
                        clean(&cp.reason), clean(&cp.evidence.join("；"))));
    }
    if run.checkpoints.iter().any(|c| c.confidence_calibrated) {
        md.push(String::new());
        md.push("> 置信度列已通过本机校准文件映射（raw 置信度保留在 JSON 的 `raw_confidence` 字段）。".into());
    }
    if let Some(obs) = run.evidence.iter().find(|e| e.kind == "observation") {
        md.push(String::new());
        md.push("## 监视观察记录（辅助参考）".into());
        md.push(String::new());
        md.push("> 由监视模型观看画面后整理，仅供时间线参考；判定以原始画面为准。".into());
        md.push(String::new());
        md.push(obs.detail.clone().unwrap_or_default());
        md.push(String::new());
    }
    if let Some(cv) = &run.cross_validation {
        md.push(String::new());
        md.push("## 多模型交叉验证".into()); md.push(String::new());
        md.push(format!("- 模式：`{}`", cv.mode));
        md.push(format!("- 投票模型是否一致：{}", if cv.agreement { "是" } else { "否" }));
        md.push(format!("- 是否升级裁决：{}", if cv.escalated { "是" } else { "否" }));
        if let Some(m) = &cv.escalation_model {
            if cv.escalated { md.push(format!("- 升级模型：`{}`", m)); }
        }
        md.push(String::new());
        md.push("| 模型 | 总判定 | 通过/不通过/存疑 | 检查点数 | 子报告 |".into());
        md.push("|---|---|---|---|---|".into());
        for r in &cv.runs {
            md.push(format!("| {} (`{}`) | {} | {}/{}/{} | {} | {} |", r.model_name, r.model_id, r.verdict.display(),
                            r.passed, r.failed, r.uncertain, r.total, r.report_path.clone().unwrap_or_default()));
        }
    }
    md.push(String::new());
    md.push("## 证据".into()); md.push(String::new());
    if run.evidence.is_empty() {
        md.push("（无附件证据，仅文字判定）".into());
    } else {
        for ev in &run.evidence {
            match ev.kind.as_str() {
                "image" | "frame" => {
                    if let Some(p) = &ev.path {
                        md.push(format!("- {}：![{}]({})  \n  文件：`{}`", ev.label, ev.label, p, p));
                    } else { md.push(format!("- {}", ev.label)); }
                }
                "transcript" | "observation" => {
                    md.push(format!("- {}：", ev.label)); md.push(String::new());
                    md.push("```".into()); md.push(ev.detail.clone().unwrap_or_default()); md.push("```".into());
                }
                _ => md.push(format!("- {}{}", ev.label, ev.detail.as_ref().map(|d| format!("：{}", d)).unwrap_or_default())),
            }
        }
    }
    md.push(String::new());
    md.push("---".into());
    md.push("由 VouchLens 本机多模态模型自动判定，仅作辅助参考；全部素材与推理均在本地完成。".into());
    std::fs::write(&url, md.join("\n")).ok()?;
    Some(url.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframe_selection_includes_first_last_and_stays_ordered() {
        assert!(select_keyframes(0, 6).is_empty());
        assert_eq!(select_keyframes(4, 6), vec![0, 1, 2, 3]);
        assert_eq!(select_keyframes(8, 6), vec![0, 1, 3, 4, 6, 7]);
        let k = select_keyframes(20, 6);
        assert_eq!(k.len(), 6);
        assert_eq!(k.first(), Some(&0));
        assert_eq!(k.last(), Some(&19));
        assert!(k.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(select_keyframes(10, 2), vec![0, 9]);
    }

    #[test]
    fn report_embeds_monitor_keyframes_and_observation() {
        let dir = std::env::temp_dir().join(format!("vouchlens-report-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let frame = dir.join("frame_01.jpg");
        std::fs::write(&frame, b"jpg").unwrap();
        let mut run = TestRun {
            id: "r1".into(), case_title: "全屏边栏导航项检查".into(),
            model_id: "qwen3-vl-4b".into(), model_name: "Qwen3-VL-4B".into(),
            started_at: "2027-01-01T11:25:35Z".into(),
            overall: Verdict::Pass,
            checkpoints: vec![CheckpointVerdict { name: "边栏有测试/记录/设置".into(), verdict: Verdict::Pass,
                                                   reason: "帧1@00:00.0 左侧边栏显示三项".into(), evidence: vec!["帧1@00:00.0".into()], ..Default::default() }],
            evidence: vec![
                EvidenceItem::new("frame", "帧1@00:00.0（监视帧）", Some(0.0), Some(frame.to_string_lossy().into_owned()), Some("1400x900".into())),
                EvidenceItem::new("observation", "监视观察记录（LFM3-Omni-2B）", None, None, Some("画面左侧有边栏".into())),
            ],
            monitor: Some(MonitorInfo { model_id: "lfm3-omni-2b".into(), model_name: "LFM3-Omni-2B".into(),
                                        target: "全屏（整个屏幕）".into(), frame_count: 3, capture_sec: 10.0, observation_path: None }),
            ..Default::default()
        };
        let tc = TestCase::new("", "", "1. 边栏有测试/记录/设置", Vec::new()).with_target("全屏（整个屏幕）");
        run.report_path = write_report(&run, &tc, &dir);
        let md = std::fs::read_to_string(run.report_path.clone().unwrap()).unwrap();
        assert!(md.contains("监视模型：LFM3-Omni-2B"));
        assert!(md.contains("监视目标：全屏（整个屏幕）"));
        assert!(md.contains("采集画面：3 帧"));
        assert!(md.contains("## 监视观察记录（辅助参考）"));
        assert!(md.contains("画面左侧有边栏"));
        assert!(md.contains("![帧1@00:00.0（监视帧）]"));
        assert!(md.contains(&frame.to_string_lossy().to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
