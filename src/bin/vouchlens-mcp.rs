use std::io::{BufRead, Write};
use std::time::{Duration, Instant};
use vouchlens::control::ControlClient;
use vouchlens::paths;

fn spawn_headless() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("无法定位程序目录")?.to_path_buf();
    let app = dir.join(paths::exe_name("vouchlens-app"));
    if !app.is_file() { return Err(format!("找不到 {}，请先编译 vouchlens-app 或直接运行桌面版", app.display())); }
    let mut cmd = std::process::Command::new(&app);
    cmd.arg("--headless").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.spawn().map_err(|e| format!("启动后台服务失败：{}", e))?;
    Ok(())
}

fn ensure_client() -> Result<ControlClient, String> {
    if let Some(c) = ControlClient::read() {
        if c.health() { return Ok(c); }
    }
    // 二次确认后拉起 headless 后台
    spawn_headless()?;
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(150));
        if let Some(c) = ControlClient::read() {
            if c.health() { return Ok(c); }
        }
    }
    Err("后台服务未在 20 秒内就绪".into())
}

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let mut client: Option<ControlClient> = None;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break; };
        let trimmed = line.trim();
        if trimmed.is_empty() { continue; }
        if client.as_ref().map(|c| !c.health()).unwrap_or(true) {
            client = None;
            match ensure_client() {
                Ok(c) => client = Some(c),
                Err(e) => {
                    let id = serde_json::from_str::<serde_json::Value>(trimmed).ok()
                        .and_then(|v| v.get("id").cloned()).unwrap_or(serde_json::Value::Null);
                    let err = serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e}});
                    let _ = writeln!(out, "{}", err);
                    let _ = out.flush();
                    continue;
                }
            }
        }
        let c = client.as_ref().unwrap();
        match c.rpc(trimmed) {
            Ok(Some(resp)) => { let _ = writeln!(out, "{}", resp); let _ = out.flush(); }
            Ok(None) => {}
            Err(e) => {
                let id = serde_json::from_str::<serde_json::Value>(trimmed).ok()
                    .and_then(|v| v.get("id").cloned()).unwrap_or(serde_json::Value::Null);
                let err = serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e}});
                let _ = writeln!(out, "{}", err);
                let _ = out.flush();
            }
        }
    }
}
