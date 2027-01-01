use vouchlens::coordinator::Coordinator;
use vouchlens::models::{TestRun, Verdict};
use vouchlens::paths;
use vouchlens::settings::AppSettings;
use vouchlens::store::Store;
use std::sync::Arc;

fn run(id: &str) -> TestRun {
    TestRun {
        id: id.into(), case_id: "c".into(), case_title: "示例".into(),
        model_id: "qwen3-vl-4b".into(), model_name: "Qwen3-VL-4B".into(),
        started_at: "2026-12-30T05:00:00Z".into(), duration_sec: 1.0,
        overall: Verdict::Pass, checkpoints: vec![], evidence: vec![],
        report_path: None, source: Some("ui".into()), client: None, cross_validation: None, monitor: None,
    }
}

#[test]
fn clear_history_wipes_db_and_local_files() {
    let root = std::env::temp_dir().join(format!("vouchlens-clear-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::env::set_var("VOUCHLENS_SUPPORT_DIR", &root);
    std::env::set_var("VOUCHLENS_LOG_DIR", root.join("logs"));

    let store = Arc::new(Store::open(paths::db_file()));
    store.save_run(&run("a")).unwrap();
    store.save_run(&run("b")).unwrap();
    std::fs::create_dir_all(paths::runs_dir().join("a")).unwrap();
    std::fs::write(paths::runs_dir().join("a").join("report.md"), "x").unwrap();
    std::fs::create_dir_all(paths::attachments_dir()).unwrap();
    std::fs::write(paths::attachments_dir().join("ev.png"), "x").unwrap();

    let coord = Coordinator::new(AppSettings::default(), store.clone());
    assert_eq!(coord.clear_history().unwrap(), 2);
    assert!(coord.history_runs().is_empty());
    assert!(!paths::runs_dir().join("a").exists());
    assert!(!paths::attachments_dir().join("ev.png").exists());
    assert!(paths::runs_dir().is_dir());
    assert!(paths::attachments_dir().is_dir());

    let _ = std::fs::remove_dir_all(&root);
}
