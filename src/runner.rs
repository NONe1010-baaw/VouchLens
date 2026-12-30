use crate::catalog::{self, ModelPreset};
use crate::engine::EngineManager;
use crate::llama::{LlamaClient, LlamaError};
use crate::media;
use crate::models::*;
use crate::paths;
use crate::prompts;
use crate::settings::AppSettings;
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

pub fn run_case(settings: &AppSettings, engine: &EngineManager, tc: &TestCase, model_id: &str,
                run_id: &str, source: &str, client: Option<&str>,
                cancel: Option<&AtomicBool>, progress: &mut dyn FnMut(&str)) -> Result<TestRun, String> {
    let started = Instant::now();
    let started_iso = now_iso();
    let preset = catalog::preset(model_id)
        .ok_or_else(|| format!("未知模型：{}", model_id))?;
    if !preset.is_available(settings) {
        return Err(format!("模型「{}」的文件还没下载完整（需要 {} 与 {}）", preset.display_name, preset.model_file, preset.mmproj_file));
    }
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

        let mut attempts = 0i32;
        let mut parsed: Option<verdict::ParsedVerdict> = None;
        let mut last_raw = String::new();
        let mut messages = base_messages.clone();
        while attempts < 2 {
            if is_cancelled(cancel) { return Err(CANCELLED.into()); }
            attempts += 1;
            let raw = match llama.chat(messages.clone(), 420, settings.temperature, template_kwargs.clone(), Duration::from_secs(900)) {
                Ok(r) => r,
                Err(LlamaError::Http(code, _)) if code >= 500 && engine_restarts_left > 0 => {
                    engine_restarts_left -= 1;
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
            cps.push(CheckpointVerdict {
                id: gen_id(), name: point.clone(), verdict: p.verdict, reason: p.reason,
                evidence: p.evidence, confidence: p.confidence, attempts: attempts as i64, raw: Some(last_raw),
            });
        } else {
            cps.push(CheckpointVerdict {
                id: gen_id(), name: point.clone(), verdict: Verdict::Uncertain,
                reason: "模型输出无法解析为判定 JSON，已标存疑待人工复核".into(),
                evidence: Vec::new(), confidence: None, attempts: attempts as i64, raw: Some(last_raw),
            });
        }
    }

    let overall = overall_verdict(&cps);
    let mut run = TestRun {
        id: run_id.to_string(), case_id: tc.id.clone(), case_title: tc.title.clone(),
        model_id: preset.id.to_string(), model_name: preset.display_name.to_string(),
        started_at: started_iso, duration_sec: started.elapsed().as_secs_f64(),
        overall, checkpoints: cps, evidence: prepared.evidence.clone(),
        report_path: None, source: Some(source.to_string()), client: client.map(String::from),
    };
    let report_path = write_report(&run, tc, &run_dir);
    run.report_path = report_path;
    run.duration_sec = started.elapsed().as_secs_f64();
    progress(&format!("完成：{}", overall.display()));
    Ok(run)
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
                "transcript" => {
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
