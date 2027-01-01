pub mod models;
pub mod paths;
pub mod settings;
pub mod catalog;
pub mod store;
pub mod checkpoint;
pub mod prompts;
pub mod verdict;
pub mod tools;
pub mod llama;
pub mod media;
pub mod whisper;
pub mod engine;
pub mod runner;
pub mod downloader;
pub mod coordinator;
pub mod mcp;
pub mod control;
pub mod calibration;
pub mod validation;
pub mod consistency;
pub mod batch;
pub mod monitor;

pub const APP_VERSION: &str = "0.3.0";
pub const APP_NAME: &str = "VouchLens";
pub const BUNDLE_ID: &str = "com.vouchlens.desktop";
pub const CONTROL_PORT: u16 = 11436;

/// CLI process exit codes (stable contract for CI/plugins).
pub const EXIT_PASS: i32 = 0;
pub const EXIT_FAIL: i32 = 1;
pub const EXIT_UNCERTAIN: i32 = 2;
pub const EXIT_ERROR: i32 = 3;
pub const EXIT_USAGE: i32 = 64;

pub fn exit_code_for_verdict(v: crate::models::Verdict) -> i32 {
    match v {
        crate::models::Verdict::Pass => EXIT_PASS,
        crate::models::Verdict::Fail => EXIT_FAIL,
        crate::models::Verdict::Uncertain => EXIT_UNCERTAIN,
    }
}
