//! Batch judgment input and synchronous worker-pool execution.
//!
//! Parallelism uses plain OS threads (no async runtime). Each worker calls the
//! same local llama-server; `model_parallel` controls its `--parallel` slots.
//! Default is 1 because local vision models are memory-heavy.

use crate::engine::EngineManager;
use crate::models::*;
use crate::runner::{self, RunOptions};
use crate::settings::AppSettings;
use crate::store::Store;
use crate::validation::ValidationPolicy;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

pub const MAX_BATCH_CASES: usize = 128;
pub const MAX_BATCH_PARALLEL: usize = 4;

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct BatchEvidence {
    pub path: String,
    pub note: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct BatchCase {
    pub title: String,
    #[serde(alias = "instruction")]
    pub steps: String,
    pub expectation: String,
    pub checkpoints: Option<Vec<String>>,
    pub evidence: Vec<BatchEvidence>,
    pub model: Option<String>,
    pub validation: Option<ValidationPolicy>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct BatchInput {
    pub parallel: usize,
    pub model: Option<String>,
    pub validation: Option<ValidationPolicy>,
    /// Internal metadata used by Coordinator/MCP (not required in batch files).
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub client: Option<String>,
    pub cases: Vec<BatchCase>,
}
impl Default for BatchInput {
    fn default() -> Self { Self { parallel: 1, model: None, validation: None, source: None, client: None, cases: Vec::new() } }
}

impl BatchCase {
    pub fn to_test_case(&self, index: usize) -> Result<TestCase, String> {
        if self.expectation.trim().is_empty() {
            return Err(format!("cases[{}].expectation 不能为空", index));
        }
        let mut atts = Vec::new();
        for (j, ev) in self.evidence.iter().enumerate() {
            let p = ev.path.trim();
            if p.is_empty() { return Err(format!("cases[{}].evidence[{}].path 不能为空", index, j)); }
            let kind = AttachmentKind::from_ext(p)
                .ok_or_else(|| format!("cases[{}].evidence[{}] 不是支持的图片/音频/视频：{}", index, j, p))?;
            let mut a = Attachment::new(p, kind);
            a.note = ev.note.trim().to_string();
            atts.push(a);
        }
        let title = if self.title.trim().is_empty() { format!("批量用例 {}", index + 1) } else { self.title.trim().to_string() };
        let mut tc = TestCase::new(&title, self.steps.trim(), self.expectation.trim(), atts);
        tc.checkpoints = self.checkpoints.clone();
        Ok(tc)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemResult {
    pub index: usize,
    pub title: String,
    pub model_id: String,
    pub run_id: String,
    pub status: String,
    pub verdict: Option<Verdict>,
    pub error: Option<String>,
    pub run: Option<TestRun>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchResult {
    pub parallel: usize,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub uncertain: usize,
    pub errors: usize,
    pub overall: Option<Verdict>,
    pub exit_code: i32,
    pub items: Vec<BatchItemResult>,
}

struct PreparedJob {
    index: usize,
    title: String,
    model_id: String,
    source: String,
    client: Option<String>,
    tc: TestCase,
    run_id: String,
    options: RunOptions,
}

pub fn validate_batch(input: &BatchInput, parallel_override: Option<usize>) -> Result<usize, String> {
    if input.cases.is_empty() { return Err("批次为空：cases 至少需要 1 个用例".into()); }
    if input.cases.len() > MAX_BATCH_CASES {
        return Err(format!("批次过大：最多 {} 个用例，当前 {}", MAX_BATCH_CASES, input.cases.len()));
    }
    let parallel = parallel_override.unwrap_or(input.parallel.max(1));
    if parallel == 0 || parallel > MAX_BATCH_PARALLEL {
        return Err(format!("parallel 必须在 1..={} 之间，当前 {}", MAX_BATCH_PARALLEL, parallel));
    }
    for (i, case) in input.cases.iter().enumerate() {
        case.to_test_case(i)?;
    }
    Ok(parallel)
}

/// Run all cases in `input` synchronously. `progress(index, message)` is called from worker threads.
pub fn run_batch<F>(
    settings: &AppSettings,
    engine: &EngineManager,
    store: Option<&Store>,
    input: &BatchInput,
    parallel_override: Option<usize>,
    progress: F,
) -> Result<BatchResult, String>
where
    F: Fn(usize, &str) + Sync,
{
    run_batch_inner(settings, engine, store, input, parallel_override, None, None, progress)
}

/// Same as `run_batch` but accepts pre-allocated run IDs and per-case cancel flags (used by Coordinator).
pub fn run_batch_inner<F>(
    settings: &AppSettings,
    engine: &EngineManager,
    store: Option<&Store>,
    input: &BatchInput,
    parallel_override: Option<usize>,
    run_ids: Option<&[String]>,
    cancel_flags: Option<&[Arc<AtomicBool>]>,
    progress: F,
) -> Result<BatchResult, String>
where
    F: Fn(usize, &str) + Sync,
{
    let parallel = validate_batch(input, parallel_override)?;
    if let Some(ids) = run_ids {
        if ids.len() != input.cases.len() { return Err("run_ids 数量与 cases 不一致".into()); }
    }
    let mut effective_settings = settings.clone();
    effective_settings.model_parallel = parallel as u16;

    let mut jobs: Vec<PreparedJob> = Vec::new();
    for (index, case) in input.cases.iter().enumerate() {
        let model_id = case.model.as_deref().map(str::trim).filter(|s| !s.is_empty())
            .or(input.model.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            .unwrap_or(effective_settings.default_model_id.as_str())
            .to_string();
        if crate::catalog::preset(&model_id).is_none() {
            return Err(format!("cases[{}] 使用了未知模型：{}", index, model_id));
        }
        let tc = case.to_test_case(index)?;
        let policy = case.validation.clone().or_else(|| input.validation.clone());
        let options = RunOptions::resolve(&effective_settings, policy)?;
        jobs.push(PreparedJob {
            index,
            title: if case.title.trim().is_empty() { format!("批量用例 {}", index + 1) } else { case.title.trim().to_string() },
            model_id,
            source: input.source.clone().unwrap_or_else(|| "cli".into()),
            client: input.client.clone(),
            tc,
            run_id: run_ids.and_then(|ids| ids.get(index).cloned()).unwrap_or_else(gen_id),
            options,
        });
    }
    if parallel > 1 {
        let first = &jobs[0].model_id;
        if jobs.iter().any(|j| &j.model_id != first) {
            return Err("parallel>1 要求批次内所有用例使用同一模型（多模型请用 parallel=1 或交叉验证）".into());
        }
        if effective_settings.model_parallel as usize != parallel {
            return Err("modelParallel 设置异常".into());
        }
    }

    let results: Vec<BatchItemResult> = if parallel <= 1 || jobs.len() == 1 {
        let mut out = Vec::new();
        for job in &jobs {
            let cancel = cancel_flags.and_then(|v| v.get(job.index)).map(|a| a.as_ref());
            out.push(execute_job(job, cancel, &effective_settings, engine, store, &progress));
        }
        out
    } else {
        let next = AtomicUsize::new(0);
        let workers = parallel.min(jobs.len());
        let (tx, rx) = mpsc::channel::<BatchItemResult>();
        let settings_ref = &effective_settings;
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let tx = tx.clone();
                let next = &next;
                let jobs = &jobs;
                let progress = &progress;
                let cancel_flags = cancel_flags;
                scope.spawn(move || {
                    loop {
                        let idx = next.fetch_add(1, Ordering::SeqCst);
                        if idx >= jobs.len() { break; }
                        let job = &jobs[idx];
                        let cancel = cancel_flags.and_then(|v| v.get(job.index)).map(|a| a.as_ref());
                        let result = execute_job(job, cancel, settings_ref, engine, store, progress);
                        if tx.send(result).is_err() { break; }
                    }
                });
            }
            drop(tx);
        });
        let mut out: Vec<BatchItemResult> = rx.iter().collect();
        out.sort_by_key(|r| r.index);
        out
    };

    let passed = results.iter().filter(|r| r.status == "completed" && r.verdict == Some(Verdict::Pass)).count();
    let failed = results.iter().filter(|r| r.status == "completed" && r.verdict == Some(Verdict::Fail)).count();
    let uncertain = results.iter().filter(|r| r.status == "completed" && r.verdict == Some(Verdict::Uncertain)).count();
    let errors = results.iter().filter(|r| r.status != "completed").count();
    let verdicts: Vec<Verdict> = results.iter().filter_map(|r| if r.status == "completed" { r.verdict } else { None }).collect();
    let overall = if errors > 0 && verdicts.is_empty() { None } else { Some(overall(&verdicts)) };
    let exit_code = if errors > 0 {
        crate::EXIT_ERROR
    } else if failed > 0 {
        crate::EXIT_FAIL
    } else if uncertain > 0 || verdicts.is_empty() {
        crate::EXIT_UNCERTAIN
    } else {
        crate::EXIT_PASS
    };
    Ok(BatchResult {
        parallel,
        total: results.len(),
        passed, failed, uncertain, errors, overall, exit_code, items: results,
    })
}

fn execute_job<F>(job: &PreparedJob, cancel: Option<&AtomicBool>, settings: &AppSettings, engine: &EngineManager, store: Option<&Store>, progress: &F) -> BatchItemResult
where F: Fn(usize, &str) + Sync {
    let mut cb = |msg: &str| progress(job.index, msg);
    match runner::run_case_with_options(settings, engine, &job.tc, &job.model_id, &job.run_id,
                                        &job.source, job.client.as_deref(), cancel, &mut cb, &job.options) {
        Ok(run) => {
            if let Some(s) = store { let _ = s.save_run(&run); }
            BatchItemResult {
                index: job.index, title: job.title.clone(), model_id: job.model_id.clone(),
                run_id: job.run_id.clone(), status: "completed".into(),
                verdict: Some(run.overall), error: None, run: Some(run),
            }
        }
        Err(e) => BatchItemResult {
            index: job.index, title: job.title.clone(), model_id: job.model_id.clone(),
            run_id: job.run_id.clone(), status: "failed".into(),
            verdict: None, error: Some(e), run: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> BatchInput {
        BatchInput {
            parallel: 1,
            model: Some("qwen3-vl-4b".into()),
            validation: None,
            source: None,
            client: None,
            cases: vec![BatchCase {
                title: "t1".into(), steps: "s".into(),
                expectation: "1. 页面可见\n2. 按钮存在".into(),
                checkpoints: None,
                evidence: vec![],
                model: None, validation: None,
            }],
        }
    }

    #[test]
    fn parses_case_and_splits_checkpoints() {
        let input = base_input();
        let p = validate_batch(&input, None).unwrap();
        assert_eq!(p, 1);
        let tc = input.cases[0].to_test_case(0).unwrap();
        let cps = crate::checkpoint::checkpoints_for(&tc);
        assert_eq!(cps, vec!["页面可见", "按钮存在"]);
    }

    #[test]
    fn rejects_empty_and_bad_evidence() {
        let mut input = base_input();
        input.cases[0].evidence.push(BatchEvidence { path: "x.txt".into(), note: String::new() });
        assert!(validate_batch(&input, None).is_err());
        let input = BatchInput::default();
        assert!(validate_batch(&input, None).is_err());
    }

    #[test]
    fn rejects_parallel_out_of_range_and_mixed_models() {
        let input = base_input();
        assert!(validate_batch(&input, Some(0)).is_err());
        assert!(validate_batch(&input, Some(5)).is_err());
        let mut input = base_input();
        input.cases.push(BatchCase { expectation: "x".into(), model: Some("lfm3-omni-2b".into()), ..Default::default() });
        let settings = AppSettings::default();
        let engine = EngineManager::new();
        // Fails before any model inference because mixed models are disallowed with parallel>1.
        let err = run_batch(&settings, &engine, None, &input, Some(2), |_, _| {}).unwrap_err();
        assert!(err.contains("同一模型"));
    }
}