use std::process::Command;

fn bin() -> &'static str { env!("CARGO_BIN_EXE_vouchlens") }

#[test]
fn help_and_usage_errors_have_stable_exit_codes() {
    let help = Command::new(bin()).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0), "help should exit 0");
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("vouchlens batch"));
    assert!(text.contains("vouchlens watch"));
    assert!(text.contains("vouchlens consistency"));
    assert!(text.contains("vouchlens calibrate"));
    assert!(text.contains("pass（通过）"));

    let unknown = Command::new(bin()).arg("nope").output().unwrap();
    assert_eq!(unknown.status.code(), Some(vouchlens::EXIT_USAGE));

    let run_without_expect = Command::new(bin()).args(["run", "--model", "qwen3-vl-4b"]).output().unwrap();
    assert_eq!(run_without_expect.status.code(), Some(vouchlens::EXIT_USAGE));

    let watch_without_expect = Command::new(bin()).arg("watch").output().unwrap();
    assert_eq!(watch_without_expect.status.code(), Some(vouchlens::EXIT_USAGE));

    let watch_bad_frames = Command::new(bin()).args(["watch", "--expect", "x", "--frames", "1"]).output().unwrap();
    assert_eq!(watch_bad_frames.status.code(), Some(vouchlens::EXIT_USAGE));

    let watch_bad_target = Command::new(bin()).args(["watch", "--expect", "x", "--target", "screen", "--app", "Safari"]).output().unwrap();
    assert_eq!(watch_bad_target.status.code(), Some(vouchlens::EXIT_USAGE));

    let consistency_bad_repeat = Command::new(bin()).args(["consistency", "--expect", "x", "--repeat", "1"]).output().unwrap();
    assert_eq!(consistency_bad_repeat.status.code(), Some(vouchlens::EXIT_USAGE));

    let calibrate_missing_args = Command::new(bin()).arg("calibrate").output().unwrap();
    assert_eq!(calibrate_missing_args.status.code(), Some(vouchlens::EXIT_USAGE));
}

#[test]
fn calibrate_command_writes_map_and_reliability_report() {
    let dir = std::env::temp_dir().join(format!("vouchlens-cal-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("samples.jsonl");
    let mut lines = String::new();
    for i in 0..20 {
        let correct = i % 3 != 0;
        let expected = "pass";
        let predicted = if correct { "pass" } else { "fail" };
        let conf = 0.55 + (i % 4) as f64 * 0.1;
        lines.push_str(&format!("{{\"expected\":\"{}\",\"predicted\":\"{}\",\"confidence\":{:.2}}}\n", expected, predicted, conf));
    }
    std::fs::write(&input, lines).unwrap();
    let map = dir.join("calibration.json");
    let report = dir.join("report.json");
    let out = Command::new(bin()).args([
        "calibrate", "--input", input.to_str().unwrap(), "--output", map.to_str().unwrap(),
        "--report", report.to_str().unwrap(), "--bins", "5",
    ]).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let map_v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&map).unwrap()).unwrap();
    assert_eq!(map_v["method"], "isotonic_pava_linear");
    assert_eq!(map_v["samples"], 20);
    let pts = map_v["points"].as_array().unwrap();
    assert!(pts.len() >= 2, "calibration map should include endpoints and fitted buckets");
    let report_v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&report).unwrap()).unwrap();
    assert!(report_v["ece_before"].as_f64().unwrap() >= 0.0);
    assert!(report_v["reliability_before"].as_array().unwrap().len() == 5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn calibration_fit_is_monotonic_and_honest_on_extremes() {
    let samples: Vec<(f64, bool)> = (0..60).map(|i| {
        let c = (i as f64) / 59.0;
        (c, c > 0.62)
    }).collect();
    let map = vouchlens::calibration::fit(&samples).unwrap();
    let mut prev = -1.0;
    for k in 0..=100 {
        let v = map.apply(k as f64 / 100.0);
        assert!((0.0..=1.0).contains(&v));
        assert!(v + 1e-12 >= prev || (v - prev).abs() < 1e-9, "must be non-decreasing");
        prev = v;
    }
    assert!(map.apply(0.9) >= map.apply(0.1));
}

#[test]
fn exit_code_mapping_is_explicit() {
    assert_eq!(vouchlens::exit_code_for_verdict(vouchlens::models::Verdict::Pass), 0);
    assert_eq!(vouchlens::exit_code_for_verdict(vouchlens::models::Verdict::Fail), 1);
    assert_eq!(vouchlens::exit_code_for_verdict(vouchlens::models::Verdict::Uncertain), 2);
}
