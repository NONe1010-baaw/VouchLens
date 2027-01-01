//! 端到端：桌面端「监视判定」按钮背后的 Coordinator 流程（默认忽略，需真实模型与屏幕捕获）。
//!
//! 运行方式（macOS 示例，使用独立数据目录与端口，避免动到用户的数据与引擎）：
//! ```bash
//! VOUCHLENS_SUPPORT_DIR=/tmp/vl_watch_coord \
//! VOUCHLENS_LOG_DIR=/tmp/vl_watch_coord/logs \
//! VOUCHLENS_RUNTIME_DIR=/Applications/VouchLens.app/Contents/Resources/runtime/bin \
//! VOUCHLENS_E2E_WATCH=1 VOUCHLENS_E2E_PORT=11535 VOUCHLENS_E2E_WATCH_APP=文本编辑 \
//! cargo test --test watch_flow -- --ignored --nocapture
//! ```
//!
//! 覆盖 GUI 主按钮的完整链路：`submit_watch` →（capturing，`stop_available=true`）→
//! `request_judge_now` 置位停止标志 → 监视模型看画面出观察记录 → 切主力模型带原帧判定
//! → 空标题自动总结 → 结果落库、报告带监视信息/观察记录小节/原始帧引用。
//! 需要有至少一个可截图的窗口（`VOUCHLENS_E2E_WATCH_APP` 按程序名/标题子串匹配，找不到则退回全屏）
//! 以及两个模型文件（`lfm3-omni-2b`、`qwen3-vl-4b`）已就绪。

use std::sync::Arc;
use std::time::{Duration, Instant};
use vouchlens::coordinator::Coordinator;
use vouchlens::models::{TestCase, Verdict};
use vouchlens::monitor;
use vouchlens::settings::AppSettings;
use vouchlens::store::Store;

#[test]
#[ignore = "真实调用两阶段模型与屏幕捕获：设 VOUCHLENS_E2E_WATCH=1 后再 --ignored 运行"]
fn coordinator_watch_flow_end_to_end() {
    if std::env::var("VOUCHLENS_E2E_WATCH").ok().as_deref() != Some("1") {
        eprintln!("跳过：未设置 VOUCHLENS_E2E_WATCH=1");
        return;
    }
    let want_app = std::env::var("VOUCHLENS_E2E_WATCH_APP").unwrap_or_else(|_| "文本编辑".into());
    let targets = monitor::list_targets();
    let target = targets
        .iter()
        .find(|t| !t.is_screen() && (t.owner.contains(&want_app) || t.title.contains(&want_app)))
        .cloned()
        .unwrap_or_else(monitor::MonitorTarget::screen);
    println!("target={}", target.label());

    let mut settings = AppSettings::load();
    if let Ok(p) = std::env::var("VOUCHLENS_E2E_PORT") {
        settings.port = p.parse().expect("VOUCHLENS_E2E_PORT 必须是端口号");
    }
    settings.monitor_interval_ms = 1000;
    settings.monitor_max_frames = 4;
    settings.monitor_max_seconds = 30;

    let store = Arc::new(Store::open_default());
    let coord = Coordinator::new(settings, store.clone());
    let tc = TestCase::new("", "", "1. 窗口里显示版本行：v0.2.2 · Rust + Slint · 三平台", vec![])
        .with_target(&target.label());
    let run_id = coord.submit_watch(tc, target.clone(), "e2e", None).expect("submit_watch 应成功");

    // 1) 等进入采集阶段，并且界面按钮条件（phase=capturing 且 stop_available）成立
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut saw_capturing = false;
    while Instant::now() < deadline {
        if let Some(l) = coord.live(&run_id) {
            if matches!(l.status.as_str(), "failed" | "cancelled") {
                panic!("监视任务提前结束：status={} error={:?}", l.status, l.error);
            }
            if l.status == "running" && l.phase == "capturing" && l.stop_available {
                saw_capturing = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(saw_capturing, "未进入 capturing（界面应显示「结束并判定」可点）");

    // 2) 让它抓一小段，再模拟用户点「结束并判定」
    std::thread::sleep(Duration::from_millis(1500));
    assert!(coord.request_judge_now(&run_id), "request_judge_now 应找到运行中的任务并返回 true");
    let l = coord.live(&run_id).unwrap();
    assert!(!l.stop_available, "点「结束并判定」后 stop_available 应立即变 false（防按钮弹回）");

    // 3) 等完整两阶段跑完
    let live = coord.wait_run(&run_id, Duration::from_secs(480));
    println!("run_id={} status={} progress={}", run_id, live.status, live.progress);
    assert_eq!(live.status, "completed", "err={:?} progress={}", live.error, live.progress);
    let run = live.result.expect("应带回 TestRun");

    let mon = run.monitor.as_ref().expect("TestRun.monitor 应记录监视信息");
    println!(
        "monitor_model={} frames={} capture_sec={:.1} title={} overall={}",
        mon.model_id, mon.frame_count, mon.capture_sec, run.case_title, run.overall.display()
    );
    assert_eq!(mon.model_id, "lfm3-omni-2b");
    assert_eq!(run.model_id, "qwen3-vl-4b");
    assert!((2..=4).contains(&mon.frame_count), "frames={}", mon.frame_count);
    assert_eq!(run.started_at.ends_with('Z'), true, "startedAt 应维持 UTC：{}", run.started_at);

    // 空标题：由主力模型总结；非空、长度合理
    assert!(!run.case_title.trim().is_empty(), "标题为空时应自动总结");
    assert!(run.case_title.chars().count() <= 24, "标题过长：{}", run.case_title);
    assert_eq!(run.overall, Verdict::Pass, "检查点：{:?}",
               run.checkpoints.iter().map(|c| (c.verdict, c.reason.clone())).collect::<Vec<_>>());

    // 报告：监视信息 + 观察记录小节 + 原始帧引用 + 证据条目
    let rp = run.report_path.clone().expect("应有报告路径");
    let report = std::fs::read_to_string(&rp).expect("读取报告");
    assert!(report.contains("监视模型：LFM3-Omni-2B"), "报告应标明监视模型");
    assert!(report.contains("采集画面："), "报告应写明采集帧数");
    assert!(report.contains("## 监视观察记录（辅助参考）"), "报告应附观察记录小节");
    assert!(report.contains("（监视帧）"), "报告应引用原始帧");
    assert!(report.contains("observation.md") || report.contains("监视观察记录（LFM3-Omni-2B）"), "报告应附观察记录证据");
    assert!(run.evidence.iter().any(|e| e.kind == "frame"), "证据里应有原始帧");
    assert!(run.evidence.iter().any(|e| e.kind == "observation"), "证据里应有观察记录");
    assert!(mon.observation_path.as_deref().map(|p| std::path::Path::new(p).is_file()).unwrap_or(false),
            "observation.md 应已写出");

    // 4) 已落库（worker 保存），且可被 Store 读回
    let saved = store.get_run(&run_id).expect("结果应已写入 Store");
    assert_eq!(saved.monitor.as_ref().map(|m| m.model_id.as_str()), Some("lfm3-omni-2b"));

    coord.shutdown();
    println!("REPORT_PATH={}", rp);
}
