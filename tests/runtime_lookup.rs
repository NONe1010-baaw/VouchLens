use std::path::PathBuf;
use std::sync::Arc;
use vouchlens::paths;
use vouchlens::settings::AppSettings;
use vouchlens::store::Store;
use vouchlens::tools;

#[test]
fn bundled_runtime_wins_over_path_and_resolves_ffprobe_sibling() {
    let root = std::env::temp_dir().join(format!("vouchlens-runtime-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["llama-server", "ffmpeg", "ffprobe"] {
        let p = bin.join(name);
        std::fs::write(&p, b"#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&p, perms).unwrap();
        }
    }
    std::env::set_var("VOUCHLENS_RUNTIME_DIR", &root);
    std::env::set_var("PATH", "/nonexistent-vouchlens-path");

    let bin = bin.canonicalize().unwrap();
    assert_eq!(paths::runtime_bin_dir().unwrap(), bin);
    assert_eq!(PathBuf::from(tools::resolve_tool("llama-server").unwrap()), bin.join("llama-server"));
    assert_eq!(PathBuf::from(tools::resolve_tool("ffmpeg").unwrap()), bin.join("ffmpeg"));
    let s = AppSettings::default();
    assert_eq!(PathBuf::from(s.resolved_ffmpeg()), bin.join("ffmpeg"));
    assert_eq!(PathBuf::from(s.resolved_ffprobe()), bin.join("ffprobe"));
    assert!(tools::enriched_path("ffmpeg").starts_with(&bin.to_string_lossy().to_string()));
    let _ = (Arc::new(Store::open(root.join("x.sqlite"))),);
    let _ = std::fs::remove_dir_all(&root);
}
