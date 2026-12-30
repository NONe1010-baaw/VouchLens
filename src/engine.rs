use crate::catalog::ModelPreset;
use crate::llama::LlamaClient;
use crate::paths;
use crate::settings::AppSettings;
use serde_json::json;
use std::fs::OpenOptions;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 管理 VouchLens 专属的 llama-server 进程（独立端口 11435，不碰其它本地模型服务）。
pub struct EngineManager {
    child: Mutex<Option<Child>>,
    loaded_preset: Mutex<Option<String>>,
    /// Serializes concurrent ensure_running calls (batch worker threads share one engine).
    start_lock: Mutex<()>,
}
impl Default for EngineManager {
    fn default() -> Self { Self { child: Mutex::new(None), loaded_preset: Mutex::new(None), start_lock: Mutex::new(()) } }
}

impl EngineManager {
    pub fn new() -> Self { Self::default() }
    pub fn log_path() -> std::path::PathBuf { paths::logs_dir().join("engine.log") }

    pub fn ready_alias(settings: &AppSettings) -> Option<String> {
        LlamaClient::new(settings.port).models(Duration::from_secs(2)).ok()?.into_iter().next()
    }

    pub fn ensure_running(&self, preset: &ModelPreset, settings: &AppSettings, progress: &mut dyn FnMut(&str)) -> Result<(), String> {
        let _start_guard = self.start_lock.lock().map_err(|_| "引擎启动锁异常".to_string())?;
        let bin = settings.resolved_engine().ok_or_else(|| format!("找不到 llama-server 可执行文件：{}", settings.engine_binary))?;
        let model_path = preset.model_path(settings);
        let mmproj_path = preset.mmproj_path(settings);
        if !std::path::Path::new(&model_path).is_file() { return Err(format!("缺少模型文件：{}", model_path)); }
        if !std::path::Path::new(&mmproj_path).is_file() { return Err(format!("缺少模型文件：{}", mmproj_path)); }
        let slots = settings.model_parallel.max(1);
        let key = format!("{}:{}", preset.id, slots);
        let stored = self.loaded_preset.lock().unwrap().clone();

        if let Some(alias) = Self::ready_alias(settings) {
            if alias == preset.alias {
                if stored.as_deref() == Some(key.as_str()) {
                    return Ok(());
                }
                // Accept an already-running compatible server when single-slot output is enough.
                if stored.is_none() && slots == 1 {
                    *self.loaded_preset.lock().unwrap() = Some(key);
                    return Ok(());
                }
            }
        }
        progress(&format!("启动本地模型引擎（{}，并发槽 {}）…", preset.display_name, slots));
        self.stop();
        if !wait_port_free(settings.port, Duration::from_secs(4)) {
            // 再试一次清理上次 VouchLens 留下的 llama-server（按 engine.pid）
            kill_tracked_pid();
            let _ = wait_port_free(settings.port, Duration::from_secs(3));
            if !wait_port_free(settings.port, Duration::from_millis(200)) {
                return Err(format!("端口 {} 仍被占用（可能是其它程序）", settings.port));
            }
        }
        self.launch(preset, settings, &bin, &model_path, &mmproj_path, slots)?;

        let deadline = Instant::now() + Duration::from_secs(240);
        let client = LlamaClient::new(settings.port);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(400));
            if let Ok(ids) = client.models(Duration::from_secs(2)) {
                if ids.iter().any(|a| a == preset.alias) {
                    *self.loaded_preset.lock().unwrap() = Some(key);
                    return Ok(());
                }
            }
            let exited = {
                let mut guard = self.child.lock().unwrap();
                match guard.as_mut() {
                    Some(c) => match c.try_wait() { Ok(Some(st)) => Some(format!("{:?}", st)), Ok(None) => None, Err(_) => None },
                    None => Some("进程未启动".into()),
                }
            };
            if let Some(status) = exited {
                return Err(format!("引擎进程提前退出（{}）；日志尾部：{}", status, tail_log(12)));
            }
        }
        self.stop();
        Err(format!("{} 240 秒内未就绪；日志：{}", preset.display_name, tail_log(12)))
    }

    fn launch(&self, preset: &ModelPreset, settings: &AppSettings, bin: &str, model_path: &str, mmproj_path: &str, slots: u16) -> Result<(), String> {
        let ctx = if preset.context_length > 0 { preset.context_length } else { settings.context_length };
        let log_path = Self::log_path();
        paths::ensure_parent(&log_path);
        let log = OpenOptions::new().create(true).append(true).open(&log_path).map_err(|e| format!("无法写引擎日志：{}", e))?;
        let log_err = log.try_clone().map_err(|e| e.to_string())?;
        let mut cmd = crate::tools::hidden_command(bin);
        cmd.args([
            "-m", model_path, "--mmproj", mmproj_path, "-c", &ctx.to_string(), "-ngl", "99",
            "--parallel", &slots.to_string(),
            "--host", "127.0.0.1", "--port", &settings.port.to_string(), "--alias", preset.alias, "--no-webui",
        ]);
        cmd.env("PATH", crate::tools::enriched_path(&settings.ffmpeg_path));
        cmd.stdin(Stdio::null()).stdout(Stdio::from(log)).stderr(Stdio::from(log_err));
        let child = cmd.spawn().map_err(|e| format!("引擎启动失败：{}", e))?;
        let pid = child.id();
        let _ = std::fs::write(paths::engine_pid_file(), serde_json::to_string(&json!({"pid": pid, "port": settings.port, "alias": preset.alias})).unwrap_or_default());
        *self.child.lock().unwrap() = Some(child);
        Ok(())
    }

    /// 停止当前管理的引擎，并清理上次遗留的 VouchLens llama-server（按 engine.pid）。
    pub fn stop(&self) {
        let taken = self.child.lock().unwrap().take();
        if let Some(mut child) = taken {
            let _ = child.kill();
            let _ = child.wait();
        }
        *self.loaded_preset.lock().unwrap() = None;
        kill_tracked_pid();
        let _ = std::fs::remove_file(paths::engine_pid_file());
    }

    pub fn is_running(&self) -> bool {
        if let Ok(mut g) = self.child.lock() {
            if let Some(c) = g.as_mut() {
                if let Ok(None) = c.try_wait() { return true; }
            }
        }
        false
    }
}
impl Drop for EngineManager {
    fn drop(&mut self) {
        let taken = self.child.lock().ok().and_then(|mut g| g.take());
        if let Some(mut child) = taken { let _ = child.kill(); let _ = child.wait(); }
        let _ = std::fs::remove_file(paths::engine_pid_file());
    }
}

fn port_open(port: u16) -> bool {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

fn wait_port_free(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !port_open(port) { return true; }
        std::thread::sleep(Duration::from_millis(150));
    }
    !port_open(port)
}

fn kill_pid(pid: u32) {
    #[cfg(windows)]
    {
        let _ = crate::tools::hidden_command("taskkill").args(["/PID", &pid.to_string(), "/F"]).output();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill").arg(pid.to_string()).output();
    }
}

fn kill_tracked_pid() {
    let p = paths::engine_pid_file();
    let Ok(text) = std::fs::read_to_string(&p) else { return; };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return; };
    let Some(pid) = v.get("pid").and_then(|x| x.as_u64()) else { return; };
    let pid = pid as u32;
    if pid == std::process::id() { return; }
    kill_pid(pid);
}

pub fn tail_log(lines: usize) -> String {
    let Ok(mut f) = std::fs::File::open(EngineManager::log_path()) else { return String::new(); };
    let mut s = String::new();
    let _ = f.read_to_string(&mut s);
    let all: Vec<&str> = s.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join("\n")
}
