use std::process::exit;
use vouchlens::catalog::{self, PRESETS};
use vouchlens::engine::EngineManager;
use vouchlens::models::*;
use vouchlens::runner;
use vouchlens::settings::AppSettings;

fn print_help() {
    println!(r#"vouchlens — 本机多模态软件测试判定 CLI

用法：
  vouchlens models                                 列出模型预设与可用状态
  vouchlens status                                 查看 11435 引擎状态
  vouchlens stop                                   停止 VouchLens 引擎进程
  vouchlens run --model <id> --expect "<期望>" [--title "<标题>"] [--instruction "<步骤>"]
               [--image <路径>]... [--audio <路径>]... [--video <路径>]... [--json] [--quiet]

示例：
  vouchlens run --model qwen3-vl-4b --title "登录弹窗" --expect "界面上有登录按钮" --image shot.png
"#);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { print_help(); return; };
    match cmd.as_str() {
        "models" => list_models(),
        "run" => run_command(&args[1..]),
        "stop" => { EngineManager::new().stop(); println!("引擎已停止"); }
        "status" => status_command(),
        "-h" | "--help" | "help" => print_help(),
        other => { eprintln!("未知命令：{}", other); print_help(); exit(2); }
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

fn run_command(args: &[String]) {
    let defaults = AppSettings::load();
    let mut model_id = defaults.default_model_id.clone();
    let mut title = "CLI 测试".to_string();
    let mut instruction = String::new();
    let mut expect = String::new();
    let mut images: Vec<String> = Vec::new();
    let mut audios: Vec<String> = Vec::new();
    let mut videos: Vec<String> = Vec::new();
    let mut json_out = false;
    let mut quiet = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let next = |i: &mut usize| -> String { *i += 1; args.get(*i).cloned().unwrap_or_default() };
        match a {
            "--model" => model_id = next(&mut i),
            "--title" => title = next(&mut i),
            "--instruction" => instruction = next(&mut i),
            "--expect" => expect = next(&mut i),
            "--image" => images.push(next(&mut i)),
            "--audio" => audios.push(next(&mut i)),
            "--video" => videos.push(next(&mut i)),
            "--json" => json_out = true,
            "--quiet" => quiet = true,
            _ => {}
        }
        i += 1;
    }
    if expect.is_empty() { eprintln!("缺少 --expect"); exit(2); }
    let mut atts: Vec<Attachment> = Vec::new();
    for p in images { atts.push(Attachment::new(&p, AttachmentKind::Image)); }
    for p in audios { atts.push(Attachment::new(&p, AttachmentKind::Audio)); }
    for p in videos { atts.push(Attachment::new(&p, AttachmentKind::Video)); }
    let tc = TestCase::new(&title, &instruction, &expect, atts);
    let settings = AppSettings::load();
    if catalog::preset(&model_id).is_none() { eprintln!("未知模型：{}", model_id); exit(2); }
    let engine = EngineManager::new();
    let run_id = gen_id();
    let mut progress = |msg: &str| {
        if !quiet && !json_out { eprintln!("▸ {}", msg); }
    };
    match runner::run_case(&settings, &engine, &tc, &model_id, &run_id, "cli", None, None, &mut progress) {
        Ok(run) => {
            if json_out {
                println!("{}", serde_json::to_string_pretty(&run).unwrap_or_default());
            } else {
                println!();
                println!("总判定：{}  （模型 {}，耗时 {:.1}s）", run.overall.display(), run.model_name, run.duration_sec);
                for (idx, cp) in run.checkpoints.iter().enumerate() {
                    let conf = cp.confidence.map(|c| format!(" {:.2}", c)).unwrap_or_default();
                    let name: String = cp.name.chars().take(40).collect();
                    println!("  {}. [{}{}] {}", idx + 1, cp.verdict.display(), conf, name);
                    println!("     理由：{}", cp.reason);
                    if !cp.evidence.is_empty() { println!("     证据：{}", cp.evidence.join("、")); }
                }
                if let Some(rp) = &run.report_path { println!("报告：{}", rp); }
            }
            engine.stop();
        }
        Err(e) => {
            eprintln!("失败：{}", e);
            engine.stop();
            exit(1);
        }
    }
}
