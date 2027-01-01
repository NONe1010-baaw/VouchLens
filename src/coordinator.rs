use crate::catalog;
use crate::engine::EngineManager;
use crate::models::*;
use crate::batch;
use crate::monitor::MonitorTarget;
use crate::runner::{self, RunOptions, WatchRequest, WatchStage};
use crate::settings::AppSettings;
use crate::validation::ValidationPolicy;
use crate::store::Store;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

const MAX_QUEUED: usize = 4;

#[derive(Debug, Clone)]
pub struct LiveRun {
    pub run_id: String,
    pub status: String,          // queued / running / completed / failed / cancelled
    pub progress: String,
    pub result: Option<TestRun>,
    pub error: Option<String>,
    pub case_title: String,
    pub model_id: String,
    pub started_at: String,
    /// 监视判定阶段：capturing / observing / judging / titling（普通判定为空）。
    pub phase: String,
    /// 采集画面阶段是否显示「结束并判定」。
    pub stop_available: bool,
}

/// 队列里的任务类型：普通（附件）判定，或屏幕/程序监视判定。
enum JobKind {
    Judge,
    Watch(WatchRequest),
}

struct Job {
    run_id: String,
    case: TestCase,
    model_id: String,
    source: String,
    client: Option<String>,
    validation: Option<ValidationPolicy>,
    kind: JobKind,
}

struct QueueState {
    jobs: VecDeque<Job>,
    active: Option<String>,
    batch_active: bool,
    shutdown: bool,
}

struct Inner {
    settings: RwLock<AppSettings>,
    store: Arc<Store>,
    engine: Arc<EngineManager>,
    queue: Mutex<QueueState>,
    cv: Condvar,
    live: Mutex<HashMap<String, LiveRun>>,
    cancel_flags: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// 监视任务：用户点「结束并判定」时置位的标志（只结束采集，不算取消）。
    stop_flags: Mutex<HashMap<String, Arc<AtomicBool>>>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

#[derive(Clone)]
pub struct Coordinator {
    inner: Arc<Inner>,
}

impl Coordinator {
    pub fn new(settings: AppSettings, store: Arc<Store>) -> Self {
        let inner = Arc::new(Inner {
            settings: RwLock::new(settings),
            store,
            engine: Arc::new(EngineManager::new()),
            queue: Mutex::new(QueueState { jobs: VecDeque::new(), active: None, batch_active: false, shutdown: false }),
            cv: Condvar::new(),
            live: Mutex::new(HashMap::new()),
            cancel_flags: Mutex::new(HashMap::new()),
            stop_flags: Mutex::new(HashMap::new()),
            worker: Mutex::new(None),
        });
        let coord = Self { inner };
        let weak = Arc::downgrade(&coord.inner);
        let handle = std::thread::Builder::new().name("vouchlens-worker".into()).spawn(move || {
            worker_loop(weak);
        }).ok();
        *coord.inner.worker.lock().unwrap() = handle;
        coord
    }

    pub fn settings(&self) -> AppSettings { self.inner.settings.read().unwrap().clone() }
    pub fn update_settings(&self, s: AppSettings) -> Result<(), String> {
        s.save()?;
        *self.inner.settings.write().unwrap() = s;
        Ok(())
    }
    pub fn store(&self) -> Arc<Store> { self.inner.store.clone() }

    pub fn engine_ready_alias(&self) -> Option<String> {
        let s = self.settings();
        EngineManager::ready_alias(&s)
    }

    pub fn submit(&self, case: TestCase, model_id: &str, source: &str, client: Option<&str>) -> Result<String, String> {
        self.submit_with_options(case, model_id, source, client, None)
    }

    pub fn submit_with_options(&self, case: TestCase, model_id: &str, source: &str, client: Option<&str>,
                               validation: Option<ValidationPolicy>) -> Result<String, String> {
        let s = self.settings();
        let preset = catalog::preset(model_id).ok_or_else(|| format!("未知模型：{}", model_id))?;
        if !preset.is_available(&s) {
            return Err(format!("模型「{}」的文件还没下载完整（需要 {} 与 {}）", preset.display_name, preset.model_file, preset.mmproj_file));
        }
        let run_id = gen_id();
        let mut q = self.inner.queue.lock().unwrap();
        if q.shutdown { return Err("应用正在退出".into()); }
        if q.batch_active { return Err("batch_in_progress：批量判定进行中，请稍后再试".into()); }
        if q.active.is_some() && q.jobs.len() >= MAX_QUEUED { return Err("queue_full：排队已满，请稍后再试".into()); }
        q.jobs.push_back(Job {
            run_id: run_id.clone(), case: case.clone(), model_id: model_id.to_string(),
            source: source.to_string(), client: client.map(String::from), validation,
            kind: JobKind::Judge,
        });
        self.inner.live.lock().unwrap().insert(run_id.clone(), LiveRun {
            run_id: run_id.clone(), status: "queued".into(), progress: "排队中…".into(),
            result: None, error: None, case_title: case.title.clone(), model_id: model_id.to_string(),
            started_at: now_iso(), phase: String::new(), stop_available: false,
        });
        self.inner.cancel_flags.lock().unwrap().insert(run_id.clone(), Arc::new(AtomicBool::new(false)));
        self.inner.cv.notify_all();
        Ok(run_id)
    }

    /// 提交一次「监视屏幕/指定程序 → 全模态小模型（<4B）获取信息 → 主力模型判定」任务。
    /// 单引擎单模型：监视阶段不加载模型，采集结束后先加载监视模型，再切到主力模型判定一次。
    pub fn submit_watch(&self, case: TestCase, target: MonitorTarget, source: &str, client: Option<&str>) -> Result<String, String> {
        let s = self.settings();
        let omni = catalog::monitor_model();
        let main = catalog::main_model();
        for p in [omni, main] {
            if !p.is_available(&s) {
                return Err(format!("模型「{}」的文件还没下载完整（需要 {} 与 {}）", p.display_name, p.model_file, p.mmproj_file));
            }
        }
        let run_id = gen_id();
        let req = WatchRequest {
            target,
            interval: s.monitor_interval(),
            max_frames: s.monitor_frame_limit(),
            max_duration: s.monitor_max_duration(),
        };
        let mut q = self.inner.queue.lock().unwrap();
        if q.shutdown { return Err("应用正在退出".into()); }
        if q.batch_active { return Err("batch_in_progress：批量判定进行中，请稍后再试".into()); }
        if q.active.is_some() && q.jobs.len() >= MAX_QUEUED { return Err("queue_full：排队已满，请稍后再试".into()); }
        q.jobs.push_back(Job {
            run_id: run_id.clone(), case: case.clone(), model_id: main.id.to_string(),
            source: source.to_string(), client: client.map(String::from), validation: None,
            kind: JobKind::Watch(req),
        });
        self.inner.live.lock().unwrap().insert(run_id.clone(), LiveRun {
            run_id: run_id.clone(), status: "queued".into(), progress: "排队中…".into(),
            result: None, error: None, case_title: case.title.clone(), model_id: main.id.to_string(),
            started_at: now_iso(), phase: String::new(), stop_available: false,
        });
        self.inner.cancel_flags.lock().unwrap().insert(run_id.clone(), Arc::new(AtomicBool::new(false)));
        self.inner.stop_flags.lock().unwrap().insert(run_id.clone(), Arc::new(AtomicBool::new(false)));
        self.inner.cv.notify_all();
        Ok(run_id)
    }

    /// 监视采集阶段：请立刻结束监视并进入观察/判定阶段。返回是否找到了该任务。
    pub fn request_judge_now(&self, run_id: &str) -> bool {
        let flag = self.inner.stop_flags.lock().unwrap().get(run_id).cloned();
        match flag {
            Some(f) => {
                f.store(true, Ordering::SeqCst);
                if let Some(l) = self.inner.live.lock().unwrap().get_mut(run_id) {
                    l.stop_available = false;
                    if l.status == "running" && l.phase == "capturing" {
                        l.progress = "正在结束监视并准备判定…".into();
                    }
                }
                true
            }
            None => false,
        }
    }

    /// Submit multiple cases as one batch. Runs on a dedicated sync thread pool;
    /// each case gets a normal runId that works with wait/get/cancel/history.
    pub fn submit_batch(&self, cases: Vec<TestCase>, model_id: &str, source: &str, client: Option<&str>,
                        parallel: usize, validation: Option<ValidationPolicy>) -> Result<Vec<String>, String> {
        if cases.is_empty() { return Err("cases 不能为空".into()); }
        let s = self.settings();
        let preset = catalog::preset(model_id).ok_or_else(|| format!("未知模型：{}", model_id))?;
        if !preset.is_available(&s) {
            return Err(format!("模型「{}」的文件还没下载完整（需要 {} 与 {}）", preset.display_name, preset.model_file, preset.mmproj_file));
        }
        let batch_cases: Vec<batch::BatchCase> = cases.iter().map(|tc| batch::BatchCase {
            title: tc.title.clone(),
            steps: tc.instruction.clone(),
            expectation: tc.expectation.clone(),
            checkpoints: tc.checkpoints.clone(),
            evidence: tc.attachments.iter().map(|a| batch::BatchEvidence { path: a.path.clone(), note: a.note.clone() }).collect(),
            model: None,
            validation: None,
        }).collect();
        let input = batch::BatchInput {
            parallel, model: Some(model_id.to_string()), validation: validation.clone(),
            source: Some(source.to_string()), client: client.map(String::from), cases: batch_cases,
        };
        batch::validate_batch(&input, Some(parallel))?;
        let run_ids: Vec<String> = (0..cases.len()).map(|_| gen_id()).collect();
        let flags: Vec<Arc<AtomicBool>> = (0..cases.len()).map(|_| Arc::new(AtomicBool::new(false))).collect();
        {
            let mut q = self.inner.queue.lock().unwrap();
            if q.shutdown { return Err("应用正在退出".into()); }
            if q.batch_active || q.active.is_some() || !q.jobs.is_empty() {
                return Err("busy：有判定正在运行或排队，完成后再提交批量".into());
            }
            q.batch_active = true;
        }
        {
            let mut live = self.inner.live.lock().unwrap();
            let mut cancel_flags = self.inner.cancel_flags.lock().unwrap();
            for (i, id) in run_ids.iter().enumerate() {
                live.insert(id.clone(), LiveRun {
                    run_id: id.clone(), status: "queued".into(), progress: "批量排队中…".into(),
                    result: None, error: None, case_title: cases[i].title.clone(),
                    model_id: model_id.to_string(), started_at: now_iso(),
                    phase: String::new(), stop_available: false,
                });
                cancel_flags.insert(id.clone(), flags[i].clone());
            }
        }
        let inner = self.inner.clone();
        let ids_for_thread = run_ids.clone();
        let flags_for_thread = flags.clone();
        let spawn_res = std::thread::Builder::new().name("vouchlens-batch".into()).spawn(move || {
            let settings = inner.settings.read().unwrap().clone();
            let ids = ids_for_thread.clone();
            let inner_progress = inner.clone();
            let progress = move |idx: usize, msg: &str| {
                if let Some(id) = ids.get(idx) {
                    if let Some(l) = inner_progress.live.lock().unwrap().get_mut(id) {
                        if l.status == "queued" { l.status = "running".into(); }
                        l.progress = msg.to_string();
                    }
                }
            };
            let result = batch::run_batch_inner(&settings, &inner.engine, Some(&inner.store), &input,
                Some(parallel), Some(&ids_for_thread), Some(&flags_for_thread), progress);
            match result {
                Ok(br) => {
                    for item in br.items {
                        if let Some(l) = inner.live.lock().unwrap().get_mut(&item.run_id) {
                            match (&item.status[..], item.run.clone()) {
                                ("completed", Some(run)) => {
                                    l.status = "completed".into();
                                    l.progress = format!("完成：{}", run.overall.display());
                                    l.result = Some(run); l.error = None;
                                }
                                _ => {
                                    l.status = "failed".into();
                                    l.progress = format!("失败：{}", item.error.clone().unwrap_or_default());
                                    l.error = item.error;
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    for id in &ids_for_thread {
                        if let Some(l) = inner.live.lock().unwrap().get_mut(id) {
                            l.status = "failed".into(); l.progress = format!("失败：{}", e);
                            l.error = Some(e.clone());
                        }
                    }
                }
            }
            {
                let mut cf = inner.cancel_flags.lock().unwrap();
                for id in &ids_for_thread { cf.remove(id); }
            }
            let mut q = inner.queue.lock().unwrap();
            q.batch_active = false;
            inner.cv.notify_all();
        });
        if let Err(e) = spawn_res {
            {
                let mut q = self.inner.queue.lock().unwrap();
                q.batch_active = false;
                self.inner.cv.notify_all();
            }
            return Err(format!("启动批量线程失败：{}", e));
        }
        Ok(run_ids)
    }

    pub fn live(&self, run_id: &str) -> Option<LiveRun> {
        self.inner.live.lock().unwrap().get(run_id).cloned()
    }

    pub fn get_run(&self, run_id: &str) -> Option<TestRun> {
        if let Some(l) = self.live(run_id) {
            if let Some(r) = l.result { return Some(r); }
        }
        self.inner.store.get_run(run_id)
    }

    /// 阻塞等待；超时返回当前 LiveRun。历史库里已有的 run 直接返回 completed。
    pub fn wait_run(&self, run_id: &str, timeout: Duration) -> LiveRun {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(l) = self.live(run_id) {
                if matches!(l.status.as_str(), "completed" | "failed" | "cancelled") { return l; }
            } else if let Some(r) = self.inner.store.get_run(run_id) {
                return LiveRun {
                    run_id: run_id.into(), status: "completed".into(), progress: String::new(),
                    result: Some(r.clone()), error: None, case_title: r.case_title.clone(),
                    model_id: r.model_id.clone(), started_at: r.started_at.clone(),
                    phase: String::new(), stop_available: false,
                };
            }
            if Instant::now() >= deadline {
                return self.live(run_id).unwrap_or(LiveRun {
                    run_id: run_id.into(), status: "failed".into(), progress: String::new(),
                    result: None, error: Some("未找到该判定记录".into()), case_title: String::new(),
                    model_id: String::new(), started_at: String::new(),
                    phase: String::new(), stop_available: false,
                });
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    }

    pub fn cancel(&self, run_id: &str) -> String {
        let status = self.live(run_id).map(|l| l.status);
        match status.as_deref() {
            Some("queued") => {
                let mut q = self.inner.queue.lock().unwrap();
                if let Some(pos) = q.jobs.iter().position(|j| j.run_id == run_id) {
                    q.jobs.remove(pos);
                    drop(q);
                    if let Some(l) = self.inner.live.lock().unwrap().get_mut(run_id) {
                        l.status = "cancelled".into(); l.progress = "已取消".into(); l.error = Some("已取消".into());
                    }
                    self.inner.cancel_flags.lock().unwrap().remove(run_id);
                    self.inner.stop_flags.lock().unwrap().remove(run_id);
                    return "cancelled".into();
                }
                drop(q);
                // Batch items are marked queued in live but not in the normal queue.
                if let Some(flag) = self.inner.cancel_flags.lock().unwrap().get(run_id).cloned() {
                    flag.store(true, Ordering::SeqCst);
                    if let Some(l) = self.inner.live.lock().unwrap().get_mut(run_id) {
                        l.progress = "正在取消…".into();
                    }
                    return "cancelling".into();
                }
                "not_running".into()
            }
            Some("running") => {
                if let Some(flag) = self.inner.cancel_flags.lock().unwrap().get(run_id).cloned() {
                    flag.store(true, Ordering::SeqCst);
                    if let Some(l) = self.inner.live.lock().unwrap().get_mut(run_id) {
                        l.progress = "正在取消…".into();
                    }
                    return "cancelling".into();
                }
                "not_running".into()
            }
            _ => "not_running".into(),
        }
    }

    pub fn history_runs(&self) -> Vec<TestRun> { self.inner.store.load_runs() }

    /// 清空全部历史记录：SQLite 里的 runs/cases、报告与附件副本、内存中的运行记录。
    pub fn clear_history(&self) -> Result<usize, String> {
        {
            let q = self.inner.queue.lock().unwrap();
            if q.batch_active || q.active.is_some() || !q.jobs.is_empty() {
                return Err("有判定正在运行或排队，完成后再清理".into());
            }
        }
        let n = self.inner.store.clear_runs()?;
        for dir in [crate::paths::runs_dir(), crate::paths::attachments_dir()] {
            if dir.exists() { let _ = std::fs::remove_dir_all(&dir); }
            let _ = std::fs::create_dir_all(&dir);
        }
        self.inner.live.lock().unwrap().clear();
        self.inner.cancel_flags.lock().unwrap().clear();
        self.inner.stop_flags.lock().unwrap().clear();
        Ok(n)
    }

    /// 退出：取消当前任务、停引擎、等后台线程结束。
    pub fn shutdown(&self) {
        {
            let mut q = self.inner.queue.lock().unwrap();
            q.shutdown = true;
            q.jobs.clear();
        }
        for (_, flag) in self.inner.cancel_flags.lock().unwrap().iter() { flag.store(true, Ordering::SeqCst); }
        for (_, flag) in self.inner.stop_flags.lock().unwrap().iter() { flag.store(true, Ordering::SeqCst); }
        self.inner.engine.stop();
        self.inner.cv.notify_all();
        if let Some(handle) = self.inner.worker.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

fn worker_loop(weak: std::sync::Weak<Inner>) {
    loop {
        let inner = match weak.upgrade() { Some(i) => i, None => return };
        let job = {
            let mut q = inner.queue.lock().unwrap();
            loop {
                if q.shutdown { return; }
                if !q.batch_active {
                    if let Some(j) = q.jobs.pop_front() {
                        q.active = Some(j.run_id.clone());
                        break Some(j);
                    }
                }
                let (guard, _) = inner.cv.wait_timeout(q, Duration::from_millis(200)).unwrap();
                q = guard;
                if q.shutdown { return; }
            }
        };
        let Some(job) = job else { continue; };
        let cancel = inner.cancel_flags.lock().unwrap().get(&job.run_id).cloned();
        let stop_flag = inner.stop_flags.lock().unwrap().get(&job.run_id).cloned();
        let is_watch = matches!(job.kind, JobKind::Watch(_));
        if let Some(l) = inner.live.lock().unwrap().get_mut(&job.run_id) {
            l.status = "running".into();
            l.progress = if is_watch { "准备监视…".into() } else { "开始判定…".into() };
            l.phase.clear();
            l.stop_available = false;
        }
        let settings = inner.settings.read().unwrap().clone();
        let live_weak = Arc::downgrade(&inner);
        let run_id_for_progress = job.run_id.clone();
        let mut progress = move |msg: &str| {
            if let Some(inner) = live_weak.upgrade() {
                if let Some(l) = inner.live.lock().unwrap().get_mut(&run_id_for_progress) {
                    l.progress = msg.to_string();
                }
            }
        };
        let options = match RunOptions::resolve(&settings, job.validation.clone()) {
            Ok(o) => o,
            Err(e) => {
                if let Some(l) = inner.live.lock().unwrap().get_mut(&job.run_id) {
                    l.status = "failed".into(); l.progress = format!("失败：{}", e); l.error = Some(e);
                }
                inner.cancel_flags.lock().unwrap().remove(&job.run_id);
                inner.stop_flags.lock().unwrap().remove(&job.run_id);
                inner.queue.lock().unwrap().active = None;
                inner.cv.notify_all();
                continue;
            }
        };
        let result = match &job.kind {
            JobKind::Judge => runner::run_case_with_options(&settings, &inner.engine, &job.case, &job.model_id, &job.run_id,
                                          &job.source, job.client.as_deref(), cancel.as_deref(), &mut progress, &options),
            JobKind::Watch(req) => {
                let mut opts = options.clone();
                opts.validation = None;
                let live_weak_stage = Arc::downgrade(&inner);
                let run_id_for_stage = job.run_id.clone();
                let mut stage_cb = move |st: WatchStage| {
                    if let Some(inner) = live_weak_stage.upgrade() {
                        if let Some(l) = inner.live.lock().unwrap().get_mut(&run_id_for_stage) {
                            l.phase = st.as_str().to_string();
                            l.stop_available = st == WatchStage::Capturing;
                        }
                    }
                };
                runner::run_watch_case(&settings, &inner.engine, &job.case, req, &job.run_id,
                                       &job.source, job.client.as_deref(), cancel.as_deref(), stop_flag.as_deref(),
                                       &mut progress, &mut stage_cb, &opts)
            }
        };
        match result {
            Ok(run) => {
                let _ = inner.store.save_run(&run);
                if let Some(l) = inner.live.lock().unwrap().get_mut(&job.run_id) {
                    l.status = "completed".into(); l.progress = format!("完成：{}", run.overall.display());
                    l.result = Some(run); l.error = None;
                    l.phase.clear(); l.stop_available = false;
                }
            }
            Err(e) if e == runner::CANCELLED => {
                if let Some(l) = inner.live.lock().unwrap().get_mut(&job.run_id) {
                    l.status = "cancelled".into(); l.progress = "已取消".into(); l.error = Some("已取消".into());
                    l.phase.clear(); l.stop_available = false;
                }
            }
            Err(e) => {
                if let Some(l) = inner.live.lock().unwrap().get_mut(&job.run_id) {
                    l.status = "failed".into(); l.progress = format!("失败：{}", e); l.error = Some(e);
                    l.phase.clear(); l.stop_available = false;
                }
            }
        }
        inner.cancel_flags.lock().unwrap().remove(&job.run_id);
        inner.stop_flags.lock().unwrap().remove(&job.run_id);
        inner.queue.lock().unwrap().active = None;
        inner.cv.notify_all();
    }
}
