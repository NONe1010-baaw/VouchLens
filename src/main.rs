#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

slint::include_modules!();

use slint::{Color, ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vouchlens::catalog::PRESETS;
use vouchlens::control::ControlServer;
use vouchlens::coordinator::Coordinator;
use vouchlens::downloader;
use vouchlens::models::*;
use vouchlens::paths;
use vouchlens::settings::AppSettings;
use vouchlens::store::Store;

struct UiState {
    coord: Coordinator,
    settings: AppSettings,
    selected_model: usize,
    attachments: Vec<Attachment>,
    current_run: Option<String>,
    running: bool,
    bench_result: Option<TestRun>,
    history: Vec<TestRun>,
    history_selected: Option<usize>,
    download_was_active: Option<String>,
    last_engine_check: Instant,
}

fn tone_of(v: Verdict) -> Color {
    match v {
        Verdict::Pass => Color::from_rgb_u8(34, 197, 94),
        Verdict::Fail => Color::from_rgb_u8(239, 68, 68),
        Verdict::Uncertain => Color::from_rgb_u8(245, 158, 11),
    }
}
fn muted_color() -> Color { Color::from_rgb_u8(152, 162, 179) }
fn warn_color() -> Color { Color::from_rgb_u8(245, 158, 11) }
fn good_color() -> Color { Color::from_rgb_u8(34, 197, 94) }
fn bad_color() -> Color { Color::from_rgb_u8(239, 68, 68) }
fn accent_color() -> Color { Color::from_rgb_u8(59, 130, 246) }

fn short_time(iso: &str) -> String {
    if iso.len() >= 16 && iso.is_ascii() {
        iso[..16].replace('T', " ")
    } else { iso.to_string() }
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 { format!("{:.2} GB", bytes as f64 / 1e9) }
    else if bytes >= 1_000_000 { format!("{:.1} MB", bytes as f64 / 1e6) }
    else if bytes >= 1000 { format!("{:.1} KB", bytes as f64 / 1e3) }
    else { format!("{} B", bytes) }
}

fn update_model_selector(app: &AppWindow, st: &UiState) {
    let preset = &PRESETS[st.selected_model % PRESETS.len()];
    let avail = preset.is_available(&st.settings);
    app.set_model_label(format!("模型：{}", preset.display_name).into());
    app.set_model_ready(avail);
    let hint = if avail {
        format!("{} · {}", preset.params, preset.notes)
    } else {
        format!("模型文件未就绪：请到「设置 → 模型管理」下载，或在设置中确认模型根目录（{}）", st.settings.models_root)
    };
    app.set_model_hint(hint.into());
}

fn refresh_files_ui(app: &AppWindow, st: &UiState) {
    let rows: Vec<FileRow> = st.attachments.iter().enumerate().map(|(i, a)| FileRow {
        idx: i as i32,
        label: a.file_name().into(),
        kind: a.kind.display().into(),
    }).collect();
    app.set_files(ModelRc::new(VecModel::from(rows)));
}

fn populate_result_ui(app: &AppWindow, run: &TestRun, progress: &str) {
    let title = if run.case_title.trim().is_empty() { "（未命名）".to_string() } else { run.case_title.clone() };
    let src = match run.source.as_deref() { Some("mcp") => "MCP", Some("cli") => "CLI", _ => "界面" };
    let cv_tag = match &run.cross_validation {
        Some(cv) if cv.escalated => " · 多模型升级裁决",
        Some(_) => " · 多模型交叉验证",
        None => "",
    };
    let meta = format!("{} · {} · {:.1} 秒 · {}{}", run.model_name, src, run.duration_sec, short_time(&run.started_at), cv_tag);
    let mut passed = 0; let mut failed = 0; let mut uncertain = 0;
    for c in &run.checkpoints {
        match c.verdict { Verdict::Pass => passed += 1, Verdict::Fail => failed += 1, Verdict::Uncertain => uncertain += 1 }
    }
    let mut headline = format!("{}（{}/{} 检查点通过）", run.overall.display(), passed, run.checkpoints.len());
    if failed > 0 { headline.push_str(&format!("；不通过 {} 项", failed)); }
    if uncertain > 0 { headline.push_str(&format!("；存疑 {} 项", uncertain)); }
    if let Some(err) = run.report_path.as_ref().filter(|_| false) { headline.push_str(err); }
    app.set_result_title(title.into());
    app.set_result_meta(meta.into());
    app.set_result_verdict(run.overall.display().into());
    app.set_result_tone(tone_of(run.overall));
    app.set_result_headline(headline.into());
    app.set_report_path(run.report_path.clone().unwrap_or_default().into());
    app.set_progress_text(progress.into());
    app.set_result_empty(false);

    let cps: Vec<CpRow> = run.checkpoints.iter().enumerate().map(|(i, c)| {
        let conf = c.confidence.map(|x| format!("{:.2}", x)).unwrap_or_else(|| "-".into());
        let conf_label = if c.confidence_calibrated { "已校准置信度" } else { "置信度" };
        CpRow {
            idx: i as i32,
            name: c.name.clone().into(),
            badge: c.verdict.display().into(),
            tone: tone_of(c.verdict),
            reason: c.reason.clone().into(),
            meta: format!("{} {} · 第 {} 次尝试", conf_label, conf, c.attempts).into(),
            evidence_text: if c.evidence.is_empty() { "".into() } else { format!("证据：{}", c.evidence.join("、")).into() },
        }
    }).collect();
    app.set_checkpoints(ModelRc::new(VecModel::from(cps)));

    let evs: Vec<EvRow> = run.evidence.iter().map(|e| {
        let detail = e.detail.clone().unwrap_or_default();
        let short: String = if detail.chars().count() > 180 { format!("{}…", detail.chars().take(180).collect::<String>()) } else { detail };
        EvRow { label: e.label.clone().into(), detail: short.into() }
    }).collect();
    app.set_evidence(ModelRc::new(VecModel::from(evs)));
}

fn populate_error_ui(app: &AppWindow, title: &str, verdict: &str, msg: &str, tone: Color) {
    app.set_result_empty(false);
    app.set_result_title(title.into());
    app.set_result_meta("".into());
    app.set_result_verdict(verdict.into());
    app.set_result_tone(tone);
    app.set_result_headline(msg.into());
    app.set_report_path("".into());
    app.set_checkpoints(ModelRc::new(VecModel::from(Vec::<CpRow>::new())));
    app.set_evidence(ModelRc::new(VecModel::from(Vec::<EvRow>::new())));
}

fn reload_history(app: &AppWindow, st: &mut UiState) {
    st.history = st.coord.history_runs();
    let rows: Vec<HistRow> = st.history.iter().enumerate().map(|(i, r)| HistRow {
        idx: i as i32,
        title: if r.case_title.trim().is_empty() { "（未命名）".to_string() } else { r.case_title.clone() }.into(),
        meta: format!("{} · {}", r.model_name, short_time(&r.started_at)).into(),
        badge: r.overall.display().into(),
        tone: tone_of(r.overall),
    }).collect();
    app.set_history(ModelRc::new(VecModel::from(rows)));
    app.set_history_empty(st.history.is_empty());
}

fn refresh_models_ui(app: &AppWindow, st: &UiState) {
    let mut rows: Vec<ModelRow> = Vec::new();
    for p in PRESETS {
        let avail = p.is_available(&st.settings);
        let lm = downloader::link_model(p.id);
        let dl = downloader::progress_of(p.id);
        let active = downloader::active_download_model_id();
        let (status, status_tone, state_label, progress, enabled) = if avail {
            ("已就绪".to_string(), good_color(), "已就绪".to_string(), 100.0, false)
        } else if let Some(d) = &dl {
            match d.state.as_str() {
                "downloading" => (format!("下载中 {:.0}%", d.percent), accent_color(), format!("下载中 {:.0}%", d.percent), d.percent, false),
                "verifying" => ("校验中…".to_string(), warn_color(), "校验中…".to_string(), d.percent, false),
                "ready" => ("已就绪".to_string(), good_color(), "已就绪".to_string(), 100.0, false),
                "failed" => ("下载失败".to_string(), bad_color(), "重试下载".to_string(), d.percent, lm.is_some() && active.as_deref() == Some(p.id) || active.is_none()),
                _ => ("未下载".to_string(), muted_color(), "下载".to_string(), 0.0, lm.is_some() && active.is_none()),
            }
        } else {
            let label = if lm.is_some() { "下载".to_string() } else { "不可下载".to_string() };
            let st_text = if p.id == "qwen3.5-4b" { "仅本地已有".to_string() } else { "未下载".to_string() };
            (st_text, muted_color(), label, 0.0, lm.is_some() && active.is_none())
        };
        let caps = format!("{}{}{}", "text/image", if p.supports_audio { "/audio" } else { "" }, if p.supports_video { "/video" } else { "" });
        let mut detail = format!("{} · {} · {}", p.params, caps, p.notes);
        if let Some(lm) = &lm {
            let total = human_size(lm.total_bytes);
            let lic = lm.license.clone().unwrap_or_default();
            let repo = lm.repo.clone().unwrap_or_default();
            detail = format!("{} · 共 {} · 许可 {} · {}\n{}", detail, total, lic, repo, {
                let mut fdesc = String::new();
                for f in &lm.files {
                    let fp = st.settings.models_root_path().join(&f.path);
                    let ok = std::fs::metadata(&fp).map(|m| m.len() == f.bytes).unwrap_or(false);
                    if !fdesc.is_empty() { fdesc.push('\n'); }
                    fdesc.push_str(&format!("{} {}", if ok { "✔" } else { "…" }, f.path));
                }
                fdesc
            });
        } else {
            let model = std::fs::metadata(p.model_path(&st.settings)).map(|m| m.len()).unwrap_or(0);
            detail = format!("{} · 本地状态：模型 {} / mmproj {}\n{}", detail,
                             if model > 0 { human_size(model) } else { "缺失".into() },
                             if std::path::Path::new(&p.mmproj_path(&st.settings)).is_file() { "存在".to_string() } else { "缺失".to_string() },
                             p.notes);
        }
        if let Some(d) = &dl {
            if let Some(err) = &d.error {
                if !err.is_empty() { detail.push_str(&format!("\n错误：{}", err)); }
            }
        }
        rows.push(ModelRow {
            id: p.id.into(), name: format!("{}（{}）", p.display_name, p.id).into(),
            status: status.into(), status_tone, detail: detail.into(),
            ready: avail, state: state_label.into(), progress: progress as f32,
            downloadable: lm.is_some(), enabled,
        });
    }
    app.set_models(ModelRc::new(VecModel::from(rows)));
    app.set_storage_info(paths::support_dir().to_string_lossy().into_owned().into());
}

fn build_ai_config() -> String {
    let exe = std::env::current_exe().ok();
    let dir = exe.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf());
    let cmd = dir.map(|d| d.join(paths::exe_name("vouchlens-mcp")))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "vouchlens-mcp".to_string());
    let obj = serde_json::json!({
        "mcpServers": { "vouchlens": { "command": cmd, "args": [] } }
    });
    serde_json::to_string_pretty(&obj).unwrap_or_default()
}

fn fill_settings_fields(app: &AppWindow, st: &UiState) {
    app.set_set_engine(st.settings.engine_binary.clone().into());
    app.set_set_ffmpeg(st.settings.ffmpeg_path.clone().into());
    app.set_set_models_root(st.settings.models_root.clone().into());
    app.set_set_whisper_model(st.settings.whisper_model.clone().into());
    app.set_set_calibration(st.settings.calibration_file.clone().into());
    app.set_set_parallel(st.settings.model_parallel.to_string().into());
    app.set_set_verify_models(st.settings.cross_validation.models.join(",").into());
    app.set_set_verify_policy(st.settings.cross_validation.mode.as_str().into());
    app.set_set_escalate_model(st.settings.cross_validation.escalation_model.clone().unwrap_or_default().into());
}

fn run_gui(coord: Coordinator, settings: AppSettings) {
    let app = AppWindow::new().expect("create window");
    let selected_model = PRESETS.iter().position(|p| p.id == settings.default_model_id).unwrap_or(0);
    let state = Rc::new(RefCell::new(UiState {
        coord: coord.clone(),
        settings: settings.clone(),
        selected_model,
        attachments: Vec::new(),
        current_run: None,
        running: false,
        bench_result: None,
        history: Vec::new(),
        history_selected: None,
        download_was_active: None,
        last_engine_check: Instant::now() - Duration::from_secs(10),
    }));
    app.set_footer_version(format!("v{} · Rust + Slint · 三平台", vouchlens::APP_VERSION).into());
    app.set_ai_config(build_ai_config().into());
    {
        let mut st = state.borrow_mut();
        update_model_selector(&app, &st);
        refresh_files_ui(&app, &st);
        refresh_models_ui(&app, &st);
        fill_settings_fields(&app, &st);
        reload_history(&app, &mut st);
        app.set_engine_status("引擎：未启动（按需加载）".into());
        app.set_toast("".into());
    }
    // 可选：直接以指定页启动（用于自动化截图 / 界面验收）
    if let Some(page) = std::env::var("VOUCHLENS_START_PAGE").ok().and_then(|v| v.parse::<i32>().ok()) {
        if (0..=2).contains(&page) {
            app.set_current_page(page);
            if page == 1 {
                let mut st = state.borrow_mut();
                reload_history(&app, &mut st);
                if let Some(idx) = std::env::var("VOUCHLENS_START_HISTORY_INDEX").ok().and_then(|v| v.parse::<usize>().ok()) {
                    if let Some(run) = st.history.get(idx).cloned() {
                        st.history_selected = Some(idx);
                        app.set_selected_history(idx as i32);
                        populate_result_ui(&app, &run, "");
                    }
                }
            } else if page == 2 {
                let st = state.borrow();
                fill_settings_fields(&app, &st);
                refresh_models_ui(&app, &st);
                if let Some(tab) = std::env::var("VOUCHLENS_START_SETTINGS_TAB").ok().and_then(|v| v.parse::<i32>().ok()) {
                    if (0..=2).contains(&tab) { app.set_settings_tab(tab); }
                }
            }
        }
    }

    // 开始判定
    {
        let weak = app.as_weak();
        let state = state.clone();
        app.on_start_clicked(move || {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();
            if st.current_run.is_some() { return; }
            let expectation = app.get_expectation_text().trim().to_string();
            if expectation.is_empty() { app.set_progress_text("请先填写期望结果".into()); return; }
            let title = app.get_title_text().trim().to_string();
            let steps = app.get_steps_text().trim().to_string();
            let preset = &PRESETS[st.selected_model % PRESETS.len()];
            if !preset.is_available(&st.settings) {
                app.set_progress_text("当前模型文件未下载完整，请先到「设置 → 模型管理」下载".into());
                return;
            }
            let tc = TestCase::new(
                if title.is_empty() { "界面测试" } else { &title },
                &steps, &expectation, st.attachments.clone(),
            );
            match st.coord.submit(tc, preset.id, "ui", None) {
                Ok(run_id) => {
                    st.current_run = Some(run_id);
                    st.running = true;
                    st.history_selected = None;
                    app.set_selected_history(-1);
                    app.set_running(true);
                    app.set_start_enabled(false);
                    app.set_progress_text("已提交，等待判定…".into());
                }
                Err(e) => { app.set_progress_text(format!("提交失败：{}", e).into()); }
            }
        });
    }
    // 取消
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_cancel_clicked(move || {
            let Some(app) = weak.upgrade() else { return; };
            let st = state.borrow();
            if let Some(id) = &st.current_run {
                let _ = st.coord.cancel(id);
                app.set_progress_text("正在取消…".into());
            }
        });
    }
    // 添加证据
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_add_evidence_clicked(move || {
            let Some(app) = weak.upgrade() else { return; };
            let picked = rfd::FileDialog::new()
                .set_title("选择证据文件（图片 / 音频 / 视频）")
                .add_filter("图片 / 音频 / 视频", &["png","jpg","jpeg","webp","bmp","gif","tif","tiff","heic","wav","mp3","m4a","aac","flac","ogg","opus","mp4","mov","mkv","webm","avi","m4v","flv"])
                .pick_files();
            if let Some(paths) = picked {
                let mut st = state.borrow_mut();
                for p in paths {
                    let s = p.to_string_lossy().into_owned();
                    let Some(kind) = AttachmentKind::from_ext(&s) else { continue; };
                    if st.attachments.iter().any(|a| a.path == s) { continue; }
                    st.attachments.push(Attachment::new(&s, kind));
                }
                refresh_files_ui(&app, &st);
            }
        });
    }
    // 移除证据
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_remove_evidence_clicked(move |idx| {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();
            let i = idx.max(0) as usize;
            if i < st.attachments.len() { st.attachments.remove(i); }
            refresh_files_ui(&app, &st);
        });
    }
    // 切换模型
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_cycle_model_clicked(move || {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();
            st.selected_model = (st.selected_model + 1) % PRESETS.len();
            st.settings.default_model_id = PRESETS[st.selected_model].id.to_string();
            let _ = st.coord.update_settings(st.settings.clone());
            update_model_selector(&app, &st);
        });
    }
    // 导航
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_nav_clicked(move |page| {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();
            app.set_current_page(page);
            match page {
                0 => {
                    if let Some(run) = st.bench_result.clone() {
                        let progress = app.get_progress_text();
                        populate_result_ui(&app, &run, &progress);
                    } else if st.current_run.is_none() {
                        app.set_result_empty(true);
                        app.set_progress_text("".into());
                    }
                }
                1 => { reload_history(&app, &mut st); app.set_history_note("".into()); }
                2 => {
                    fill_settings_fields(&app, &st);
                    refresh_models_ui(&app, &st);
                    app.set_toast("".into());
                }
                _ => {}
            }
        });
    }
    // 清空记录（本地数据库 + 报告/附件副本 + 界面列表）
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_clear_history_clicked(move || {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();
            match st.coord.clear_history() {
                Ok(n) => {
                    st.bench_result = None;
                    st.history_selected = None;
                    st.current_run = None;
                    app.set_running(false);
                    app.set_selected_history(-1);
                    app.set_result_empty(true);
                    app.set_result_title("".into());
                    app.set_result_meta("".into());
                    app.set_result_verdict("".into());
                    app.set_result_headline("".into());
                    app.set_report_path("".into());
                    app.set_progress_text("".into());
                    app.set_checkpoints(ModelRc::new(VecModel::from(Vec::<CpRow>::new())));
                    app.set_evidence(ModelRc::new(VecModel::from(Vec::<EvRow>::new())));
                    reload_history(&app, &mut st);
                    app.set_history_note(format!("已清空 {} 条记录（本地数据库、报告与附件）", n).into());
                }
                Err(e) => { app.set_history_note(format!("清空失败：{}", e).into()); }
            }
        });
    }
    // 选择历史记录
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_select_history_clicked(move |idx| {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();
            let i = idx.max(0) as usize;
            if let Some(run) = st.history.get(i).cloned() {
                st.history_selected = Some(i);
                app.set_selected_history(idx);
                populate_result_ui(&app, &run, "");
            }
        });
    }
    // 下载模型
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_download_model_clicked(move |id| {
            let Some(app) = weak.upgrade() else { return; };
            let id = id.to_string();
            let settings = state.borrow().settings.clone();
            match downloader::start_download(&id, settings) {
                Ok(p) => {
                    let msg = if p.state == "ready" { format!("{} 已就绪", id) } else { format!("开始下载 {} …", id) };
                    let mut st = state.borrow_mut();
                    st.download_was_active = if p.state == "ready" { None } else { Some(id.clone()) };
                    app.set_download_status(msg.into());
                    refresh_models_ui(&app, &st);
                }
                Err(e) => { app.set_download_status(format!("无法下载：{}", e).into()); }
            }
        });
    }
    // 保存设置
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_save_settings_clicked(move |engine, ffmpeg, models_root, whisper, calibration, parallel, verify_models, verify_policy, escalate_model| {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();
            if models_root.trim().is_empty() {
                app.set_toast("模型根目录不能为空".into());
                return;
            }
            let parallel_n: u16 = match parallel.trim().parse::<u16>() {
                Ok(n) if (1..=4).contains(&n) => n,
                _ => { app.set_toast("批量并发槽位必须是 1 到 4 的整数".into()); return; }
            };
            let cal = calibration.trim().to_string();
            if !cal.is_empty() && !paths::expand(&cal).is_file() {
                app.set_toast(format!("校准表文件不存在：{}", cal).into());
                return;
            }
            let Some(mode) = vouchlens::validation::ValidationMode::parse(verify_policy.trim()) else {
                app.set_toast("未知交叉验证策略".into());
                return;
            };
            let models: Vec<String> = verify_models.split(',').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect();
            for m in &models {
                if vouchlens::catalog::preset(m).is_none() {
                    app.set_toast(format!("未知投票模型：{}", m).into());
                    return;
                }
            }
            let escalation = escalate_model.trim().to_string();
            let cross_validation = if mode == vouchlens::validation::ValidationMode::Off {
                vouchlens::validation::ValidationPolicy::default()
            } else {
                if models.is_empty() {
                    app.set_toast("开启交叉验证时至少填写一个投票模型".into());
                    return;
                }
                if mode == vouchlens::validation::ValidationMode::EscalateOnDisagreement {
                    if escalation.is_empty() || vouchlens::catalog::preset(&escalation).is_none() {
                        app.set_toast("escalate_on_disagreement 需要填写有效的升级模型".into());
                        return;
                    }
                }
                vouchlens::validation::ValidationPolicy {
                    mode,
                    models,
                    escalation_model: if escalation.is_empty() { None } else { Some(escalation) },
                }
            };
            st.settings.engine_binary = engine.trim().to_string();
            st.settings.ffmpeg_path = if ffmpeg.trim().is_empty() { "ffmpeg".into() } else { ffmpeg.trim().to_string() };
            st.settings.models_root = models_root.trim().to_string();
            st.settings.whisper_model = whisper.trim().to_string();
            st.settings.calibration_file = cal;
            st.settings.model_parallel = parallel_n;
            st.settings.cross_validation = cross_validation;
            match st.coord.update_settings(st.settings.clone()) {
                Ok(_) => {
                    app.set_toast("设置已保存".into());
                    update_model_selector(&app, &st);
                    refresh_models_ui(&app, &st);
                    st.last_engine_check = Instant::now() - Duration::from_secs(10);
                }
                Err(e) => { app.set_toast(format!("保存失败：{}", e).into()); }
            }
        });
    }
    // 刷新模型状态
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_refresh_models_clicked(move || {
            let Some(app) = weak.upgrade() else { return; };
            let st = state.borrow();
            refresh_models_ui(&app, &st);
        });
    }

    // 定时轮询：运行进度 / 引擎状态 / 模型下载
    let timer = Timer::default();
    {
        let weak = app.as_weak();
        let state = state.clone();
        timer.start(TimerMode::Repeated, Duration::from_millis(250), move || {
            let Some(app) = weak.upgrade() else { return; };
            let mut st = state.borrow_mut();

            // 1) 当前运行
            if let Some(run_id) = st.current_run.clone() {
                if let Some(live) = st.coord.live(&run_id) {
                    let terminal = matches!(live.status.as_str(), "completed" | "failed" | "cancelled");
                    if terminal {
                        st.current_run = None;
                        st.running = false;
                        match live.status.as_str() {
                            "completed" => {
                                let run = live.result.clone().or_else(|| st.coord.get_run(&run_id));
                                if let Some(run) = run {
                                    let progress = format!("完成：{}", run.overall.display());
                                    populate_result_ui(&app, &run, &progress);
                                    st.bench_result = Some(run);
                                }
                            }
                            "cancelled" => {
                                let msg = "判定已取消".to_string();
                                populate_error_ui(&app, &live.case_title, "已取消", &msg, warn_color());
                                app.set_progress_text(msg.clone().into());
                                st.bench_result = None;
                            }
                            _ => {
                                let msg = live.error.clone().unwrap_or_else(|| live.progress.clone());
                                populate_error_ui(&app, &live.case_title, "执行失败", &msg, bad_color());
                                app.set_progress_text(format!("失败：{}", msg).into());
                                st.bench_result = None;
                            }
                        }
                        reload_history(&app, &mut st);
                    } else {
                        st.running = true;
                        app.set_progress_text(live.progress.into());
                    }
                } else {
                    st.current_run = None;
                    st.running = false;
                }
            }

            // 2) 按钮状态
            let exp_ok = !app.get_expectation_text().trim().is_empty();
            let preset = &PRESETS[st.selected_model % PRESETS.len()];
            let ready = preset.is_available(&st.settings);
            app.set_running(st.running || st.current_run.is_some());
            app.set_start_enabled(exp_ok && ready && st.current_run.is_none());

            // 3) 引擎状态（每 2 秒）
            if st.last_engine_check.elapsed() >= Duration::from_secs(2) {
                st.last_engine_check = Instant::now();
                match vouchlens::engine::EngineManager::ready_alias(&st.settings) {
                    Some(alias) => {
                        app.set_engine_ready(true);
                        app.set_engine_status(format!("引擎：就绪（{}）", alias).into());
                    }
                    None => {
                        app.set_engine_ready(false);
                        app.set_engine_status("引擎：未启动（按需加载）".into());
                    }
                }
            }

            // 4) 模型下载进度（每 500ms 左右；随 250ms 定时器轮询）
            let active_now = downloader::active_download_model_id();
            let prev = st.download_was_active.clone();
            if prev != active_now || active_now.is_some() {
                if let Some(id) = &active_now {
                    if let Some(p) = downloader::progress_of(id) {
                        let msg = match p.state.as_str() {
                            "verifying" => format!("正在校验 {} 的 SHA-256…", id),
                            _ => format!("正在下载 {}：{:.1}%（{} / {}，{:.1} MB/s）", id, p.percent,
                                         human_size(p.downloaded_bytes), human_size(p.total_bytes), p.speed_bps / 1e6),
                        };
                        app.set_download_status(msg.into());
                    }
                } else if let Some(prev_id) = &prev {
                    if let Some(p) = downloader::progress_of(prev_id) {
                        if p.state == "ready" {
                            app.set_download_status(format!("{} 下载完成，已就绪", prev_id).into());
                        } else if p.state == "failed" {
                            app.set_download_status(format!("{} 下载失败：{}", prev_id, p.error.clone().unwrap_or_default()).into());
                        }
                    }
                    st.download_was_active = None;
                    update_model_selector(&app, &st);
                } else if active_now.is_some() {
                    st.download_was_active = active_now.clone();
                }
                refresh_models_ui(&app, &st);
            }
        });
    }

    let _ = app.run();
    drop(timer);
    coord.shutdown();
}

fn main() {
    let headless = std::env::args().any(|a| a == "--headless");
    let settings = AppSettings::load();
    let store = Arc::new(Store::open_default());
    let coord = Coordinator::new(settings.clone(), store);
    let control = if settings.mcp_enabled {
        match ControlServer::start(coord.clone(), vouchlens::CONTROL_PORT, None) {
            Ok(s) => Some(s),
            Err(e) => { eprintln!("{}", e); None }
        }
    } else { None };

    if headless {
        // 无界面后台模式：供 vouchlens-mcp stdio 桥按需拉起
        loop { std::thread::sleep(Duration::from_secs(3600)); }
    }

    run_gui(coord.clone(), settings);
    drop(control);
    let _ = APP_VERSION_STR;
}

const APP_VERSION_STR: &str = vouchlens::APP_VERSION;
