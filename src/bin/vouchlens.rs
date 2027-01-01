use std::process::exit;
use vouchlens::batch::{self, BatchInput};
use vouchlens::calibration::{self, CalibrationMap};
use vouchlens::catalog::{self, PRESETS};
use vouchlens::consistency;
use vouchlens::engine::EngineManager;
use vouchlens::models::*;
use vouchlens::runner::{self, RunOptions};
use vouchlens::settings::AppSettings;
use vouchlens::store::Store;
use vouchlens::validation::{ValidationMode, ValidationPolicy};
use vouchlens::{EXIT_ERROR, EXIT_USAGE};

fn print_help() {
    println!(r#"vouchlens — 本机多模态软件测试判定 CLI

用法：
  vouchlens models                                 列出模型预设与可用状态
  vouchlens status                                 查看 11435 引擎状态
  vouchlens stop                                   停止 VouchLens 引擎进程
  vouchlens run --model <id> --expect "<期望>" [选项]
  vouchlens watch --expect "<期望>" [--target screen|window] [--window-id <id>|--app "<程序>"] [选项]
  vouchlens batch --file <batch.json> [--parallel 1-4] [--json] [--out <结果.json>]
  vouchlens consistency --expect "<期望>" --repeat 2-10 [--min-agreement 0.8] [--json]
  vouchlens calibrate --input <评估结果.jsonl|json> --output <校准表.json> [--report <报告.json>] [--bins 10]

run / consistency 通用选项：
  --title "<标题>"（run 留空时由模型自动总结）  --instruction "<步骤>"  --checkpoint "<检查点>"（可多次，最多 12 个）
  --image <路径>（可多次） --audio <路径>（可多次） --video <路径>（可多次）
  --calibration <校准表.json>       覆盖设置里的校准文件
  --verify-models <id,id>          多模型交叉验证的投票模型
  --verify-policy require_all|escalate_on_disagreement
  --escalate-model <id>            分歧时升级裁决的模型
  --json --quiet

watch（屏幕/程序监视判定，两阶段：监视模型 LFM3-Omni-2B 看画面 → 主力模型 Qwen3-VL-4B 判定）：
  --expect "<期望>"                 必填；分行或编号会自动拆成检查点
  --steps "<操作说明>"             可选  --title "<标题>"（默认留空，由模型自动总结）
  --target screen|window           监视整个屏幕（默认）或指定程序窗口（window 仅 macOS）
  --window-id <窗口编号> / --app "<程序名>"   选指定程序窗口（编号或程序名取自 --list-targets）
  --list-targets                   列出当前可监视的全屏与窗口
  --frames <2-20>  --seconds <10-600>  --interval-ms <1000-60000>
                                   采集帧数上限、最长时长、抓帧间隔（默认取设置：8 帧 / 60 秒 / 5000 毫秒）
  --json --quiet                   输出格式同 run（退出码同 run）

退出码（run / watch）：
  0 = pass（通过）  1 = fail（不通过）  2 = uncertain（存疑）
  3 = 执行/配置错误  64 = 命令行用法错误
  batch 聚合退出码：有错误 3；否则有 fail 1；否则有 uncertain 2；否则 0。
  consistency：分析完成 0；低于 --min-agreement 时 1；错误 3；用法错误 64。

示例：
  vouchlens run --model qwen3-vl-4b --title "登录弹窗" --expect "界面上有登录按钮" --image shot.png
  vouchlens run --expect "按钮可见" --image shot.png --verify-models qwen3-vl-4b,lfm3-omni-2b --verify-policy require_all
  vouchlens watch --list-targets
  vouchlens watch --app "Safari浏览器" --expect "左侧边栏包含测试、记录、设置三个导航项" --frames 6 --seconds 30
"#);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { print_help(); return; };
    match cmd.as_str() {
        "models" => list_models(),
        "run" => run_command(&args[1..]),
        "watch" => watch_command(&args[1..]),
        "batch" => batch_command(&args[1..]),
        "consistency" => consistency_command(&args[1..]),
        "calibrate" => calibrate_command(&args[1..]),
        "stop" => { EngineManager::new().stop(); println!("引擎已停止"); }
        "status" => status_command(),
        "-h" | "--help" | "help" => print_help(),
        other => { eprintln!("未知命令：{}", other); print_help(); exit(EXIT_USAGE); }
    }
}

fn list_models() {
    let s = AppSettings::load();
    for p in PRESETS {
        let ok = p.is_available(&s);
        let size = std::fs::metadata(p.model_path(&s)).map(|m| m.len()).unwrap_or(0);
        let size_str = if size > 0 { format!("{:.2}GB", size as f64 / 1e9) } else { "-".into() };
        println!("{} {:<14} {:<5} {}  {}", if ok { "✅" } else { "❌" }, p.id, p.params, size_str, p.display_name);
        println!("   {}", p.notes);
        if !ok { println!("   缺文件：{} 或 {}", p.model_path(&s), p.mmproj_path(&s)); }
    }
}

fn status_command() {
    let s = AppSettings::load();
    match EngineManager::ready_alias(&s) {
        Some(alias) => println!("端口 {}：就绪（{}）", s.port, alias),
        None => println!("端口 {}：未启动 / 未加载", s.port),
    }
}

struct CaseArgs {
    model_id: String,
    title: String,
    instruction: String,
    expect: String,
    checkpoints: Vec<String>,
    attachments: Vec<Attachment>,
    json: bool,
    quiet: bool,
    calibration: Option<String>,
    validation: Option<ValidationPolicy>,
}

fn take_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i).cloned().ok_or_else(|| format!("{} 缺少参数值", flag))
}

fn build_validation(policy_raw: Option<String>, models_raw: Option<String>, escalate: Option<String>) -> Result<Option<ValidationPolicy>, String> {
    if policy_raw.is_none() && models_raw.is_none() && escalate.is_none() { return Ok(None); }
    let mode = match policy_raw.as_deref() {
        Some(s) => ValidationMode::parse(s).ok_or_else(|| format!("未知 --verify-policy：{}", s))?,
        None => if escalate.is_some() { ValidationMode::EscalateOnDisagreement } else { ValidationMode::RequireAll },
    };
    if mode == ValidationMode::Off { return Ok(None); }
    let models = models_raw.map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();
    if let Some(m) = &escalate {
        if catalog::preset(m.trim()).is_none() { return Err(format!("未知 --escalate-model：{}", m)); }
    }
    let p = ValidationPolicy { mode, models, escalation_model: escalate.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) };
    Ok(Some(p))
}

fn parse_case_args(args: &[String]) -> Result<CaseArgs, String> {
    let defaults = AppSettings::load();
    let mut out = CaseArgs {
        model_id: defaults.default_model_id.clone(),
        title: String::new(),
        instruction: String::new(),
        expect: String::new(),
        checkpoints: Vec::new(),
        attachments: Vec::new(),
        json: false,
        quiet: false,
        calibration: None,
        validation: None,
    };
    let mut images: Vec<String> = Vec::new();
    let mut audios: Vec<String> = Vec::new();
    let mut videos: Vec<String> = Vec::new();
    let mut verify_models: Option<String> = None;
    let mut verify_policy: Option<String> = None;
    let mut escalate_model: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--model" => out.model_id = take_value(args, &mut i, a)?,
            "--title" => out.title = take_value(args, &mut i, a)?,
            "--instruction" | "--steps" => out.instruction = take_value(args, &mut i, a)?,
            "--expect" => out.expect = take_value(args, &mut i, a)?,
            "--checkpoint" => {
                let c = take_value(args, &mut i, a)?.trim().to_string();
                if !c.is_empty() { out.checkpoints.push(c); }
            }
            "--image" => images.push(take_value(args, &mut i, a)?),
            "--audio" => audios.push(take_value(args, &mut i, a)?),
            "--video" => videos.push(take_value(args, &mut i, a)?),
            "--calibration" => out.calibration = Some(take_value(args, &mut i, a)?),
            "--verify-models" => verify_models = Some(take_value(args, &mut i, a)?),
            "--verify-policy" => verify_policy = Some(take_value(args, &mut i, a)?),
            "--escalate-model" => escalate_model = Some(take_value(args, &mut i, a)?),
            "--json" => out.json = true,
            "--quiet" => out.quiet = true,
            other => return Err(format!("未知选项：{}", other)),
        }
        i += 1;
    }
    if out.expect.trim().is_empty() { return Err("缺少 --expect".into()); }
    if out.checkpoints.len() > vouchlens::checkpoint::MAX_CHECKPOINTS {
        return Err(format!("--checkpoint 最多 {} 个", vouchlens::checkpoint::MAX_CHECKPOINTS));
    }
    for p in images { out.attachments.push(Attachment::new(&p, AttachmentKind::Image)); }
    for p in audios { out.attachments.push(Attachment::new(&p, AttachmentKind::Audio)); }
    for p in videos { out.attachments.push(Attachment::new(&p, AttachmentKind::Video)); }
    out.validation = build_validation(verify_policy, verify_models, escalate_model)?;
    Ok(out)
}

fn build_options(settings: &AppSettings, args: &CaseArgs) -> Result<RunOptions, String> {
    let mut settings = settings.clone();
    if let Some(p) = &args.calibration {
        if !std::path::Path::new(p).is_file() { return Err(format!("校准文件不存在：{}", p)); }
        settings.calibration_file = p.clone();
    }
    RunOptions::resolve(&settings, args.validation.clone())
}

fn run_command(args: &[String]) {
    let ca = match parse_case_args(args) {
        Ok(a) => a,
        Err(e) => { eprintln!("参数错误：{}", e); exit(EXIT_USAGE); }
    };
    let defaults = AppSettings::load();
    if catalog::preset(&ca.model_id).is_none() { eprintln!("未知模型：{}", ca.model_id); exit(EXIT_USAGE); }
    let options = match build_options(&defaults, &ca) {
        Ok(o) => o,
        Err(e) => { eprintln!("配置错误：{}", e); exit(EXIT_ERROR); }
    };
    let mut atts_from_cp = ca.attachments.clone();
    let mut tc = TestCase::new(&ca.title, &ca.instruction, &ca.expect, std::mem::take(&mut atts_from_cp));
    if !ca.checkpoints.is_empty() { tc.checkpoints = Some(ca.checkpoints.clone()); }
    let engine = EngineManager::new();
    let run_id = gen_id();
    let mut progress = |msg: &str| {
        if !ca.quiet && !ca.json { eprintln!("▸ {}", msg); }
    };
    match runner::run_case_with_options(&defaults, &engine, &tc, &ca.model_id, &run_id, "cli", None, None, &mut progress, &options) {
        Ok(run) => {
            // UI/CLI/MCP share one SQLite history.
            let _ = Store::open_default().save_run(&run);
            if ca.json {
                println!("{}", serde_json::to_string_pretty(&run).unwrap_or_default());
            } else {
                println!();
                println!("总判定：{}  （模型 {}，耗时 {:.1}s）", run.overall.display(), run.model_name, run.duration_sec);
                for (idx, cp) in run.checkpoints.iter().enumerate() {
                    let conf = cp.confidence.map(|c| format!(" {:.2}{}", c, if cp.confidence_calibrated { "（已校准）" } else { "" })).unwrap_or_default();
                    let name: String = cp.name.chars().take(40).collect();
                    println!("  {}. [{}{}] {}", idx + 1, cp.verdict.display(), conf, name);
                    println!("     理由：{}", cp.reason);
                    if !cp.evidence.is_empty() { println!("     证据：{}", cp.evidence.join("、")); }
                }
                if let Some(cv) = &run.cross_validation {
                    println!("交叉验证：{}（投票模型一致：{}，升级裁决：{}）",
                             cv.mode, if cv.agreement { "是" } else { "否" }, if cv.escalated { "是" } else { "否" });
                }
                if let Some(rp) = &run.report_path { println!("报告：{}", rp); }
            }
            engine.stop();
            exit(vouchlens::exit_code_for_verdict(run.overall));
        }
        Err(e) => {
            eprintln!("失败：{}", e);
            engine.stop();
            exit(EXIT_ERROR);
        }
    }
}

struct WatchArgs {
    title: String,
    instruction: String,
    expect: String,
    checkpoints: Vec<String>,
    calibration: Option<String>,
    json: bool,
    quiet: bool,
    list_targets: bool,
    target: Option<String>,
    window_id: Option<u64>,
    app: Option<String>,
    frames: Option<usize>,
    seconds: Option<f64>,
    interval_ms: Option<u64>,
}

fn parse_watch_args(args: &[String]) -> Result<WatchArgs, String> {
    let mut out = WatchArgs {
        title: String::new(), instruction: String::new(), expect: String::new(), checkpoints: Vec::new(),
        calibration: None, json: false, quiet: false, list_targets: false,
        target: None, window_id: None, app: None, frames: None, seconds: None, interval_ms: None,
    };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--title" => out.title = take_value(args, &mut i, a)?,
            "--instruction" | "--steps" => out.instruction = take_value(args, &mut i, a)?,
            "--expect" => out.expect = take_value(args, &mut i, a)?,
            "--checkpoint" => {
                let c = take_value(args, &mut i, a)?.trim().to_string();
                if !c.is_empty() { out.checkpoints.push(c); }
            }
            "--calibration" => out.calibration = Some(take_value(args, &mut i, a)?),
            "--list-targets" => out.list_targets = true,
            "--target" => out.target = Some(take_value(args, &mut i, a)?),
            "--window-id" => {
                let v = take_value(args, &mut i, a)?;
                out.window_id = Some(v.parse::<u64>().map_err(|_| "--window-id 必须是非负整数".to_string())?);
            }
            "--app" => out.app = Some(take_value(args, &mut i, a)?),
            "--frames" => {
                let v = take_value(args, &mut i, a)?;
                out.frames = Some(v.parse::<usize>().map_err(|_| "--frames 必须是整数".to_string())?);
            }
            "--seconds" => {
                let v = take_value(args, &mut i, a)?;
                out.seconds = Some(v.parse::<f64>().map_err(|_| "--seconds 必须是数字".to_string())?);
            }
            "--interval-ms" => {
                let v = take_value(args, &mut i, a)?;
                out.interval_ms = Some(v.parse::<u64>().map_err(|_| "--interval-ms 必须是整数".to_string())?);
            }
            "--json" => out.json = true,
            "--quiet" => out.quiet = true,
            other => return Err(format!("未知选项：{}", other)),
        }
        i += 1;
    }
    if out.list_targets { return Ok(out); }
    if out.expect.trim().is_empty() { return Err("缺少 --expect".into()); }
    if out.checkpoints.len() > vouchlens::checkpoint::MAX_CHECKPOINTS {
        return Err(format!("--checkpoint 最多 {} 个", vouchlens::checkpoint::MAX_CHECKPOINTS));
    }
    if let Some(f) = out.frames {
        if !(2..=20).contains(&f) { return Err("--frames 必须在 2..=20 之间".into()); }
    }
    if let Some(s) = out.seconds {
        if !(10.0..=600.0).contains(&s) { return Err("--seconds 必须在 10..=600 之间".into()); }
    }
    if let Some(ms) = out.interval_ms {
        if !(1000..=60000).contains(&ms) { return Err("--interval-ms 必须在 1000..=60000 之间".into()); }
    }
    if let Some(t) = &out.target {
        if t != "screen" && t != "window" { return Err("--target 只能是 screen 或 window".into()); }
    }
    if out.target.as_deref() == Some("screen") && (out.window_id.is_some() || out.app.is_some()) {
        return Err("--target screen 不能和 --window-id / --app 同时使用".into());
    }
    Ok(out)
}

fn print_targets(targets: &[vouchlens::monitor::MonitorTarget], json: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(targets).unwrap_or_default());
        return;
    }
    println!("可监视的目标：");
    for (i, t) in targets.iter().enumerate() {
        let extra = match t.kind {
            vouchlens::monitor::MonitorKind::Screen => String::new(),
            vouchlens::monitor::MonitorKind::Window => format!("  [窗口编号 {}]", t.window_id),
        };
        println!("  {}  {}{}", i, t.label(), extra);
    }
    if targets.len() <= 1 {
        println!("  （没有列出程序窗口：当前平台仅支持全屏，或没有屏幕录制权限）");
    }
}

fn watch_command(args: &[String]) {
    let wa = match parse_watch_args(args) {
        Ok(a) => a,
        Err(e) => { eprintln!("参数错误：{}", e); exit(EXIT_USAGE); }
    };
    let mut settings = AppSettings::load();
    if wa.list_targets {
        print_targets(&vouchlens::monitor::list_targets(), wa.json);
        return;
    }
    let targets = vouchlens::monitor::list_targets();
    let target = if let Some(id) = wa.window_id {
        match targets.iter().find(|t| !t.is_screen() && t.window_id == id) {
            Some(t) => t.clone(),
            None => { eprintln!("找不到窗口编号 {}（窗口可能已关闭，用 --list-targets 查看）", id); exit(EXIT_USAGE); }
        }
    } else if let Some(name) = &wa.app {
        let needle = name.trim().to_lowercase();
        match targets.iter().find(|t| !t.is_screen() && (t.owner.to_lowercase().contains(&needle) || t.title.to_lowercase().contains(&needle))) {
            Some(t) => t.clone(),
            None => { eprintln!("找不到名字含「{}」的程序窗口（用 --list-targets 查看当前窗口）", name); exit(EXIT_USAGE); }
        }
    } else {
        vouchlens::monitor::MonitorTarget::screen()
    };
    if !target.is_screen() && target.window_id == 0 {
        eprintln!("目标窗口无效"); exit(EXIT_USAGE);
    }
    for p in [catalog::monitor_model(), catalog::main_model()] {
        if !p.is_available(&settings) {
            eprintln!("模型「{}」的文件还没下载完整（需要 {} 与 {}）", p.display_name, p.model_file, p.mmproj_file);
            exit(EXIT_ERROR);
        }
    }
    if let Some(p) = &wa.calibration {
        if !std::path::Path::new(p).is_file() { eprintln!("校准文件不存在：{}", p); exit(EXIT_ERROR); }
        settings.calibration_file = p.clone();
    }
    let mut options = match RunOptions::resolve(&settings, None) {
        Ok(o) => o,
        Err(e) => { eprintln!("配置错误：{}", e); exit(EXIT_ERROR); }
    };
    options.validation = None; // 监视判定固定两阶段单模型，不做多模型交叉验证

    let frames = wa.frames.unwrap_or_else(|| settings.monitor_frame_limit());
    let max_duration = match wa.seconds {
        Some(s) => std::time::Duration::from_secs_f64(s),
        None => settings.monitor_max_duration(),
    };
    let interval = match wa.interval_ms {
        Some(ms) => std::time::Duration::from_millis(ms),
        None => match wa.seconds {
            // 指定了 --seconds 且未指定间隔：在时长内均匀采满 frames 帧
            Some(s) => std::time::Duration::from_millis(((s * 1000.0) / frames.max(1) as f64).max(1000.0) as u64),
            None => settings.monitor_interval(),
        },
    };
    let req = runner::WatchRequest { target: target.clone(), interval, max_frames: frames, max_duration };

    let mut tc = TestCase::new(&wa.title, &wa.instruction, &wa.expect, Vec::new()).with_target(&target.label());
    if !wa.checkpoints.is_empty() { tc.checkpoints = Some(wa.checkpoints.clone()); }
    let engine = EngineManager::new();
    let run_id = gen_id();
    let mut progress = |msg: &str| {
        if !wa.quiet && !wa.json { eprintln!("▸ {}", msg); }
    };
    let mut stage = |st: runner::WatchStage| {
        if !wa.quiet && !wa.json {
            let name = match st {
                runner::WatchStage::Capturing => "监视采集（不加载模型）",
                runner::WatchStage::Observing => "监视模型观看画面整理观察记录",
                runner::WatchStage::Judging => "主力模型判定",
                runner::WatchStage::Titling => "总结标题",
            };
            eprintln!("── [阶段] {}", name);
        }
    };
    match runner::run_watch_case(&settings, &engine, &tc, &req, &run_id, "cli", None, None, None, &mut progress, &mut stage, &options) {
        Ok(run) => {
            let _ = Store::open_default().save_run(&run);
            if wa.json {
                println!("{}", serde_json::to_string_pretty(&run).unwrap_or_default());
            } else {
                println!();
                if let Some(m) = &run.monitor {
                    println!("监视：{} · 目标 {} · {} 帧 · {:.1} 秒", m.model_name, m.target, m.frame_count, m.capture_sec);
                }
                println!("标题：{}", if run.case_title.trim().is_empty() { "（未命名）" } else { &run.case_title });
                println!("总判定：{}  （判定模型 {}，总耗时 {:.1}s）", run.overall.display(), run.model_name, run.duration_sec);
                for (idx, cp) in run.checkpoints.iter().enumerate() {
                    let conf = cp.confidence.map(|c| format!(" {:.2}{}", c, if cp.confidence_calibrated { "（已校准）" } else { "" })).unwrap_or_default();
                    let name: String = cp.name.chars().take(40).collect();
                    println!("  {}. [{}{}] {}", idx + 1, cp.verdict.display(), conf, name);
                    println!("     理由：{}", cp.reason);
                    if !cp.evidence.is_empty() { println!("     证据：{}", cp.evidence.join("、")); }
                }
                if let Some(rp) = &run.report_path { println!("报告：{}", rp); }
            }
            engine.stop();
            exit(vouchlens::exit_code_for_verdict(run.overall));
        }
        Err(e) => {
            eprintln!("失败：{}", e);
            engine.stop();
            exit(EXIT_ERROR);
        }
    }
}

fn batch_command(args: &[String]) {
    let mut file: Option<String> = None;
    let mut parallel: Option<usize> = None;
    let mut model: Option<String> = None;
    let mut json_out = false;
    let mut quiet = false;
    let mut out_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--file" => file = Some(take_value(args, &mut i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); })),
            "--parallel" => {
                let v = take_value(args, &mut i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); });
                parallel = Some(v.parse::<usize>().unwrap_or_else(|_| { eprintln!("--parallel 必须是整数"); exit(EXIT_USAGE); }));
            }
            "--model" => model = Some(take_value(args, &mut i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); })),
            "--json" => json_out = true,
            "--quiet" => quiet = true,
            "--out" => out_path = Some(take_value(args, &mut i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); })),
            other => { eprintln!("未知选项：{}", other); exit(EXIT_USAGE); }
        }
        i += 1;
    }
    let Some(file) = file else { eprintln!("缺少 --file"); exit(EXIT_USAGE); };
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => { eprintln!("无法读取批量文件 {}：{}", file, e); exit(EXIT_ERROR); }
    };
    let mut input: BatchInput = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => { eprintln!("批量文件不是合法 JSON：{}", e); exit(EXIT_USAGE); }
    };
    if let Some(m) = model { input.model = Some(m); }
    let settings = AppSettings::load();
    let engine = EngineManager::new();
    let store = Store::open_default();
    let progress = |idx: usize, msg: &str| {
        if !quiet && !json_out { eprintln!("[{}/{}] {}", idx + 1, input.cases.len(), msg); }
    };
    match batch::run_batch(&settings, &engine, Some(&store), &input, parallel, progress) {
        Ok(result) => {
            if let Some(p) = &out_path {
                if let Err(e) = std::fs::write(p, serde_json::to_string_pretty(&result).unwrap_or_default()) {
                    eprintln!("写入 --out 失败：{}", e);
                }
            }
            if json_out {
                println!("{}", serde_json::to_string_pretty(&result).unwrap_or_default());
            } else {
                println!("批量完成：{} 条（并行 {}） 通过 {} / 不通过 {} / 存疑 {} / 错误 {}",
                         result.total, result.parallel, result.passed, result.failed, result.uncertain, result.errors);
                for item in &result.items {
                    if let Some(run) = &item.run {
                        println!("  [{}] {} → {}（{}）", item.index + 1, item.title, run.overall.display(), item.run_id);
                    } else {
                        println!("  [{}] {} → 错误：{}", item.index + 1, item.title, item.error.clone().unwrap_or_default());
                    }
                }
                if let Some(p) = &out_path { println!("结果：{}", p); }
            }
            engine.stop();
            exit(result.exit_code);
        }
        Err(e) => {
            eprintln!("批量失败：{}", e);
            engine.stop();
            exit(EXIT_ERROR);
        }
    }
}

fn consistency_command(args: &[String]) {
    let mut repeat: usize = 3;
    let mut min_agreement: Option<f64> = None;
    let mut out_path: Option<String> = None;
    let mut pass_args: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--repeat" => {
                let v = take_value(args, &mut i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); });
                repeat = v.parse::<usize>().unwrap_or_else(|_| { eprintln!("--repeat 必须是整数"); exit(EXIT_USAGE); });
            }
            "--min-agreement" => {
                let v = take_value(args, &mut i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); });
                min_agreement = Some(v.parse::<f64>().unwrap_or_else(|_| { eprintln!("--min-agreement 必须是数字"); exit(EXIT_USAGE); }));
            }
            "--out" => out_path = Some(take_value(args, &mut i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); })),
            _ => pass_args.push(args[i].clone()),
        }
        i += 1;
    }
    if !(2..=10).contains(&repeat) {
        eprintln!("--repeat 必须在 2..=10 之间");
        exit(EXIT_USAGE);
    }
    let ca = match parse_case_args(&pass_args) {
        Ok(a) => a,
        Err(e) => { eprintln!("参数错误：{}", e); exit(EXIT_USAGE); }
    };
    if catalog::preset(&ca.model_id).is_none() { eprintln!("未知模型：{}", ca.model_id); exit(EXIT_USAGE); }
    let settings = AppSettings::load();
    let options = match build_options(&settings, &ca) {
        Ok(o) => o,
        Err(e) => { eprintln!("配置错误：{}", e); exit(EXIT_ERROR); }
    };
    let engine = EngineManager::new();
    let store = Store::open_default();
    let mut runs: Vec<TestRun> = Vec::new();
    let base_title = if ca.title.trim().is_empty() { "一致性检查".to_string() } else { ca.title.clone() };
    for n in 0..repeat {
        let title = format!("{}（一致性 {}/{}）", base_title, n + 1, repeat);
        let mut tc = TestCase::new(&title, &ca.instruction, &ca.expect, ca.attachments.clone());
        if !ca.checkpoints.is_empty() { tc.checkpoints = Some(ca.checkpoints.clone()); }
        let run_id = gen_id();
        let mut progress = |msg: &str| {
            if !ca.quiet && !ca.json { eprintln!("▸ [{}/{}] {}", n + 1, repeat, msg); }
        };
        match runner::run_case_with_options(&settings, &engine, &tc, &ca.model_id, &run_id, "cli", None, None, &mut progress, &options) {
            Ok(run) => {
                let _ = store.save_run(&run);
                if !ca.json && !ca.quiet {
                    eprintln!("  第 {}/{} 次：{}", n + 1, repeat, run.overall.display());
                }
                runs.push(run);
            }
            Err(e) => {
                eprintln!("一致性检查失败：{}", e);
                engine.stop();
                exit(EXIT_ERROR);
            }
        }
    }
    engine.stop();
    let report = consistency::analyze(&runs);
    let payload = serde_json::json!({
        "repeats": report.repeats,
        "run_ids": report.run_ids,
        "overall_distribution": report.overall_distribution,
        "overall_agreement": report.overall_agreement,
        "overall_entropy_bits": report.overall_entropy_bits,
        "mean_checkpoint_agreement": report.mean_checkpoint_agreement,
        "min_checkpoint_agreement": report.min_checkpoint_agreement,
        "max_checkpoint_entropy_bits": report.max_checkpoint_entropy_bits,
        "unstable_checkpoints": report.unstable_checkpoints,
        "per_checkpoint": report.per_checkpoint,
        "min_agreement_threshold": min_agreement,
    });
    if let Some(p) = &out_path {
        if let Err(e) = std::fs::write(p, serde_json::to_string_pretty(&payload).unwrap_or_default()) {
            eprintln!("写入 --out 失败：{}", e);
        }
    }
    if ca.json {
        println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
    } else {
        println!("一致性报告（{} 次）：整体一致率 {:.2}，平均检查点一致率 {:.2}，最小 {:.2}，最大检查点熵 {:.2} bit",
                 report.repeats, report.overall_agreement, report.mean_checkpoint_agreement,
                 report.min_checkpoint_agreement, report.max_checkpoint_entropy_bits);
        if !report.unstable_checkpoints.is_empty() {
            println!("不稳定检查点索引：{:?}", report.unstable_checkpoints);
        }
        if let Some(p) = &out_path { println!("结果：{}", p); }
    }
    if let Some(threshold) = min_agreement {
        if report.overall_agreement < threshold { exit(1); }
    }
}

fn calibrate_command(args: &[String]) {
    let mut input_path: Option<String> = None;
    let mut output_path: Option<String> = None;
    let mut report_path: Option<String> = None;
    let mut bins: usize = 10;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let val = |i: &mut usize| take_value(args, i, a).unwrap_or_else(|e| { eprintln!("{}", e); exit(EXIT_USAGE); });
        match a {
            "--input" => input_path = Some(val(&mut i)),
            "--output" => output_path = Some(val(&mut i)),
            "--report" => report_path = Some(val(&mut i)),
            "--bins" => {
                let v = val(&mut i);
                bins = v.parse::<usize>().unwrap_or_else(|_| { eprintln!("--bins 必须是整数"); exit(EXIT_USAGE); });
            }
            other => { eprintln!("未知选项：{}", other); exit(EXIT_USAGE); }
        }
        i += 1;
    }
    let (Some(input_path), Some(output_path)) = (input_path, output_path) else {
        eprintln!("calibrate 需要 --input 和 --output");
        exit(EXIT_USAGE);
    };
    if bins == 0 || bins > 100 { eprintln!("--bins 必须在 1..=100 之间"); exit(EXIT_USAGE); }
    let text = match std::fs::read_to_string(&input_path) {
        Ok(t) => t,
        Err(e) => { eprintln!("无法读取 {}：{}", input_path, e); exit(EXIT_ERROR); }
    };
    let samples = match calibration::samples_from_jsonl(&text) {
        Ok(s) => s,
        Err(e) => { eprintln!("校准输入无效：{}", e); exit(EXIT_ERROR); }
    };
    let map = match calibration::fit(&samples) {
        Ok(m) => m,
        Err(e) => { eprintln!("拟合失败：{}", e); exit(EXIT_ERROR); }
    };
    if let Err(e) = map.save(std::path::Path::new(&output_path)) {
        eprintln!("写入校准表失败：{}", e);
        exit(EXIT_ERROR);
    }
    let reliability_before = calibration::reliability_bins(&samples, bins);
    let ece_before = calibration::expected_calibration_error(&samples, bins);
    let calibrated_samples: Vec<(f64, bool)> = samples.iter().map(|(c, ok)| (map.apply(*c), *ok)).collect();
    let reliability_after = calibration::reliability_bins(&calibrated_samples, bins);
    let ece_after = calibration::expected_calibration_error(&calibrated_samples, bins);
    let report = serde_json::json!({
        "samples": samples.len(),
        "bins": bins,
        "ece_before": ece_before,
        "ece_after_in_sample": ece_after,
        "note": "ece_after_in_sample 是在拟合样本上的结果，不是留出集指标；请用未参与拟合的评估集复验。",
        "reliability_before": reliability_before,
        "reliability_after_in_sample": reliability_after,
        "calibration_file": output_path,
    });
    if let Some(p) = &report_path {
        if let Err(e) = std::fs::write(p, serde_json::to_string_pretty(&report).unwrap_or_default()) {
            eprintln!("写入校准报告失败：{}", e);
        }
    }
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    println!("校准表已写入：{}", output_path);
}

#[allow(dead_code)]
fn load_calibration_checked(path: &str) -> Result<CalibrationMap, String> {
    CalibrationMap::load(std::path::Path::new(path))
}