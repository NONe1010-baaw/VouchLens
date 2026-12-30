use crate::coordinator::Coordinator;
use crate::mcp::{self, MCPDispatcher};
use crate::paths;
use crate::APP_VERSION;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;
use std::sync::Mutex;

pub struct ControlServer {
    pub port: u16,
    pub token: String,
    server: Arc<tiny_http::Server>,
    join: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl ControlServer {
    /// 启动本机控制服务器：只监听 127.0.0.1，Bearer token 鉴权；token 写入 control.json（0600）。
    pub fn start(coord: Coordinator, port: u16, token_override: Option<String>) -> Result<Self, String> {
        let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| format!("控制服务启动失败：{}", e))?;
        let server = Arc::new(server);
        let token = token_override.unwrap_or_else(generate_token);
        paths::ensure_parent(&paths::control_file());
        let obj = json!({
            "port": port, "token": token, "pid": std::process::id(),
            "version": APP_VERSION, "scheme": "http"
        });
        let cf = paths::control_file();
        std::fs::write(&cf, serde_json::to_string(&obj).unwrap_or_default()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&cf, std::fs::Permissions::from_mode(0o600));
        }
        let dispatcher = Arc::new(MCPDispatcher::new(coord));
        let srv = server.clone();
        let tok = token.clone();
        let handle = std::thread::Builder::new().name("vouchlens-control".into()).spawn(move || {
            for request in srv.incoming_requests() {
                handle_request(request, &dispatcher, &tok);
            }
        }).map_err(|e| e.to_string())?;
        Ok(Self { port, token, server, join: Mutex::new(Some(handle)) })
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.server.unblock();
        if let Ok(mut g) = self.join.lock() {
            if let Some(h) = g.take() { let _ = h.join(); }
        }
        let _ = std::fs::remove_file(paths::control_file());
    }
}

fn generate_token() -> String {
    (0..4).map(|_| format!("{:016x}", fastrand::u64(..))).collect()
}

fn handle_request(mut req: tiny_http::Request, dispatcher: &MCPDispatcher, token: &str) {
    let method = req.method().as_str().to_ascii_uppercase();
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or(&url).to_string();
    let mut headers: HashMap<String, String> = HashMap::new();
    for h in req.headers() {
        let k = h.field.as_str().as_str().to_ascii_lowercase();
        headers.insert(k, h.value.as_str().to_string());
    }
    let mut body = Vec::new();
    {
        let reader = req.as_reader();
        let _ = reader.take(16 * 1024 * 1024).read_to_end(&mut body);
    }

    if method == "GET" && path == "/health" {
        respond_json(req, 200, &json!({"ok": true, "app": "VouchLens", "version": APP_VERSION}));
        return;
    }

    let authorized = headers.get("authorization").map(|v| v.trim() == format!("Bearer {}", token)).unwrap_or(false);

    if method == "POST" && path == "/control/rpc" {
        if !authorized { respond_json(req, 401, &json!({"error": "unauthorized"})); return; }
        let text = String::from_utf8_lossy(&body).into_owned();
        match dispatcher.handle_json(&text, false) {
            Some(out) => respond_raw(req, 200, out),
            None => respond_raw(req, 204, String::new()),
        }
        return;
    }

    if method == "POST" && path == "/mcp" {
        if !authorized { respond_json(req, 401, &json!({"error": "unauthorized"})); return; }
        let text = String::from_utf8_lossy(&body).into_owned();
        let parsed: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => {
                respond_json(req, 400, &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}));
                return;
            }
        };
        if let Some((code, msg)) = mcp::validate_mcp_http_headers(&parsed, &headers) {
            respond_json(req, 400, &json!({"jsonrpc": "2.0", "id": null, "error": {"code": code, "message": msg}}));
            return;
        }
        match dispatcher.handle_json(&text, true) {
            Some(out) => respond_raw(req, 200, out),
            None => respond_raw(req, 202, String::new()),
        }
        return;
    }

    respond_json(req, 404, &json!({"error": "not_found"}));
}

fn respond_json(req: tiny_http::Request, status: u16, value: &Value) {
    respond_raw(req, status, serde_json::to_string(value).unwrap_or_else(|_| "{}".into()));
}

fn respond_raw(req: tiny_http::Request, status: u16, body: String) {
    let header = tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap();
    let cache = tiny_http::Header::from_bytes(&b"Cache-Control"[..], &b"no-store"[..]).unwrap();
    let resp = tiny_http::Response::from_string(body)
        .with_status_code(tiny_http::StatusCode(status))
        .with_header(header)
        .with_header(cache);
    let _ = req.respond(resp);
}

/// 客户端调用辅助：读取 control.json 并请求本机控制服务（vouchlens-mcp 使用）。
pub struct ControlClient {
    pub port: u16,
    pub token: String,
    pub pid: Option<u32>,
}
impl ControlClient {
    pub fn read() -> Option<Self> {
        let text = std::fs::read_to_string(paths::control_file()).ok()?;
        let v: Value = serde_json::from_str(&text).ok()?;
        Some(Self {
            port: v.get("port").and_then(|x| x.as_u64())? as u16,
            token: v.get("token").and_then(|x| x.as_str())?.to_string(),
            pid: v.get("pid").and_then(|x| x.as_u64()).map(|p| p as u32),
        })
    }
    pub fn health(&self) -> bool {
        let client = match reqwest::blocking::Client::builder().timeout(std::time::Duration::from_millis(1200)).no_proxy().build() { Ok(c) => c, Err(_) => return false };
        client.get(format!("http://127.0.0.1:{}/health", self.port)).send().map(|r| r.status().is_success()).unwrap_or(false)
    }
    pub fn rpc(&self, body: &str) -> Result<Option<String>, String> {
        let client = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(3600)).no_proxy().build().map_err(|e| e.to_string())?;
        let resp = client.post(format!("http://127.0.0.1:{}/control/rpc", self.port))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send().map_err(|e| e.to_string())?;
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        if !status.is_success() { return Err(format!("控制服务返回 HTTP {}：{}", status.as_u16(), text)); }
        if status.as_u16() == 204 || text.trim().is_empty() { Ok(None) } else { Ok(Some(text)) }
    }
}
