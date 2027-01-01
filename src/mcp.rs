use crate::catalog::{self, PRESETS};
use crate::coordinator::{Coordinator, LiveRun};
use crate::downloader;
use crate::models::*;
use crate::validation::ValidationPolicy;
use crate::APP_VERSION;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const MODERN_VERSION: &str = "2026-07-28";
pub const SUPPORTED_VERSIONS: &[&str] = &["2026-07-28"];
pub const LEGACY_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
pub const META_CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
pub const META_CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
pub const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

pub const TOOL_NAMES: &[&str] = &[
    "vouchlens_status", "vouchlens_judge", "vouchlens_judge_batch", "vouchlens_consistency",
    "vouchlens_run_wait", "vouchlens_run_get",
    "vouchlens_run_cancel", "vouchlens_history_list", "vouchlens_report_get",
    "vouchlens_models_list", "vouchlens_models_download",
];

pub struct MCPDispatcher { pub coord: Coordinator }
pub struct MCPToolOutput { pub is_error: bool, pub text: String, pub structured: Value }

impl MCPDispatcher {
    pub fn new(coord: Coordinator) -> Self { Self { coord } }

    fn server_info(&self) -> Value { json!({"name": "vouchlens", "version": APP_VERSION, "title": "VouchLens 多模态判定器"}) }
    fn capabilities(&self) -> Value { json!({"tools": {"listChanged": false}, "resources": {"subscribe": false, "listChanged": false}}) }
    fn instructions(&self) -> &'static str {
        "VouchLens 是多模态测试判定器：用本机 ≤4B 模型按期望结果逐检查点给出 通过/不通过/存疑。先调 vouchlens_status 看模型和权限；再调 vouchlens_judge 传期望结果和证据文件绝对路径（图片/音频/视频）；未完成时用 vouchlens_run_wait 继续等。批量用例用 vouchlens_judge_batch，稳定性量化用 vouchlens_consistency。"
    }

    pub fn handle(&self, message: &Value, require_modern: bool) -> Option<Value> {
        let obj = message.as_object()?;
        let has_id = obj.contains_key("id");
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        let Some(method) = obj.get("method").and_then(|m| m.as_str()) else {
            return if has_id { Some(error_response(id, -32600, "Invalid Request: missing method", None)) } else { None };
        };
        if let Some(v) = obj.get("jsonrpc").and_then(|v| v.as_str()) {
            if v != "2.0" { return if has_id { Some(error_response(id, -32600, "Invalid Request: jsonrpc must be \"2.0\"", None)) } else { None }; }
        }
        if !has_id { return None; }
        let params = match obj.get("params") {
            None | Some(Value::Null) => json!({}),
            Some(Value::Object(_)) => obj.get("params").unwrap().clone(),
            Some(_) => return Some(error_response(id, -32602, "Invalid params: params must be an object", None)),
        };
        let meta = params.get("_meta");
        let pv = meta.and_then(|m| m.get(META_PROTOCOL_VERSION)).and_then(|v| v.as_str());
        let caps = meta.and_then(|m| m.get(META_CLIENT_CAPABILITIES));
        let mut modern = false;
        if require_modern {
            let Some(pv) = pv else { return Some(error_response(id, -32602, "Invalid params: missing _meta.io.modelcontextprotocol/protocolVersion", None)); };
            if !SUPPORTED_VERSIONS.contains(&pv) {
                return Some(error_response(id, -32022, &format!("Unsupported protocol version: {}", pv), Some(json!({"supportedVersions": SUPPORTED_VERSIONS}))));
            }
            if caps.is_none() { return Some(error_response(id, -32602, "Invalid params: missing _meta.io.modelcontextprotocol/clientCapabilities", None)); }
            modern = true;
        } else if let Some(pv) = pv {
            if !SUPPORTED_VERSIONS.contains(&pv) {
                return Some(error_response(id, -32022, &format!("Unsupported protocol version: {}", pv), Some(json!({"supportedVersions": SUPPORTED_VERSIONS}))));
            }
            if caps.is_none() { return Some(error_response(id, -32602, "Invalid params: missing _meta.io.modelcontextprotocol/clientCapabilities", None)); }
            modern = true;
        }

        match method {
            "server/discover" => {
                if !modern { return Some(error_response(id, -32602, "Invalid params: server/discover requires _meta.io.modelcontextprotocol/protocolVersion and _meta.io.modelcontextprotocol/clientCapabilities", None)); }
                let result = json!({
                    "resultType": "complete", "supportedVersions": SUPPORTED_VERSIONS,
                    "capabilities": self.capabilities(), "instructions": self.instructions(),
                    "ttlMs": 60000, "cacheScope": "private",
                    "_meta": { META_SERVER_INFO: self.server_info() }
                });
                Some(ok_response(id, result))
            }
            "initialize" => {
                let requested = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or("");
                let chosen = if LEGACY_VERSIONS.contains(&requested) { requested } else { LEGACY_VERSIONS[0] };
                Some(ok_response(id, json!({
                    "protocolVersion": chosen, "capabilities": self.capabilities(),
                    "serverInfo": self.server_info(), "instructions": self.instructions()
                })))
            }
            "ping" => Some(ok_response(id, if modern { with_server_meta(json!({}), &self.server_info()) } else { json!({}) })),
            "tools/list" => {
                let result = json!({"tools": tools()});
                Some(ok_response(id, if modern { with_modern_cache(with_server_meta(result, &self.server_info())) } else { result }))
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
                    return Some(error_response(id, -32602, "Invalid params: tool name is required", None));
                };
                if !TOOL_NAMES.contains(&name) {
                    return Some(error_response(id, -32602, &format!("Unknown tool: {}", name), Some(json!({"availableTools": TOOL_NAMES}))));
                }
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let client_info = meta.and_then(|m| m.get(META_CLIENT_INFO));
                let out = self.call_tool(name, &args, client_info);
                let mut result = json!({
                    "content": [{"type": "text", "text": out.text}],
                    "structuredContent": out.structured,
                    "isError": out.is_error
                });
                if modern { result = with_server_meta(result, &self.server_info()); }
                Some(ok_response(id, result))
            }
            "resources/list" => {
                let result = json!({"resources": self.resources()});
                Some(ok_response(id, if modern { with_modern_cache(with_server_meta(result, &self.server_info())) } else { result }))
            }
            "resources/templates/list" => {
                let result = json!({"resourceTemplates": resource_templates()});
                Some(ok_response(id, if modern { with_modern_cache(with_server_meta(result, &self.server_info())) } else { result }))
            }
            "resources/read" => {
                let Some(uri) = params.get("uri").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
                    return Some(error_response(id, -32602, "Invalid params: uri is required", None));
                };
                match self.read_resource(uri) {
                    Some(content) => {
                        let result = json!({"contents": [content]});
                        Some(ok_response(id, if modern { with_modern_cache(with_server_meta(result, &self.server_info())) } else { result }))
                    }
                    None => Some(error_response(id, -32602, &format!("Resource not found: {}", uri), None)),
                }
            }
            "prompts/list" => {
                let result = json!({"prompts": []});
                Some(ok_response(id, if modern { with_modern_cache(with_server_meta(result, &self.server_info())) } else { result }))
            }
            "notifications/initialized" | "notifications/cancelled" => None,
            _ => Some(error_response(id, -32601, &format!("Method not found: {}", method), None)),
        }
    }

    pub fn handle_json(&self, text: &str, require_modern: bool) -> Option<String> {
        let v: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => return Some(serde_json::to_string(&error_response(Value::Null, -32700, "Parse error", None)).unwrap_or_default()),
        };
        if let Some(arr) = v.as_array() {
            let outs: Vec<Value> = arr.iter().filter_map(|m| self.handle(m, require_modern)).collect();
            if outs.is_empty() { return None; }
            return Some(serde_json::to_string(&Value::Array(outs)).unwrap_or_default());
        }
        self.handle(&v, require_modern).map(|r| serde_json::to_string(&r).unwrap_or_default())
    }

    fn resources(&self) -> Vec<Value> {
        let runs = self.coord.history_runs();
        let mut out: Vec<Value> = Vec::new();
        for r in runs.into_iter().take(20) {
            let title = if r.case_title.is_empty() { "（未命名）".to_string() } else { r.case_title.clone() };
            out.push(json!({
                "uri": format!("vouchlens://runs/{}/report", r.id),
                "name": format!("报告：{}", title),
                "mimeType": "text/markdown",
                "description": format!("{} · {} · {}", r.overall.display(), r.model_name, r.started_at)
            }));
        }
        out
    }

    fn read_resource(&self, uri: &str) -> Option<Value> {
        let rest = uri.strip_prefix("vouchlens://runs/")?;
        let (id, kind) = rest.rsplit_once('/')?;
        let run = self.coord.get_run(id)?;
        match kind {
            "report" => {
                let path = run.report_path.clone()?;
                let text = std::fs::read_to_string(&path).ok()?;
                Some(json!({"uri": uri, "mimeType": "text/markdown", "text": text}))
            }
            "result" => {
                let text = serde_json::to_string_pretty(&run).ok()?;
                Some(json!({"uri": uri, "mimeType": "application/json", "text": text}))
            }
            _ => None,
        }
    }

    pub fn call_tool(&self, name: &str, args: &Value, client_info: Option<&Value>) -> MCPToolOutput {
        let out = match name {
            "vouchlens_status" => self.tool_status(),
            "vouchlens_judge" => self.tool_judge(args, client_info),
            "vouchlens_judge_batch" => self.tool_judge_batch(args, client_info),
            "vouchlens_consistency" => self.tool_consistency(args, client_info),
            "vouchlens_run_wait" => self.tool_run_wait(args),
            "vouchlens_run_get" => self.tool_run_get(args),
            "vouchlens_run_cancel" => self.tool_run_cancel(args),
            "vouchlens_history_list" => self.tool_history_list(args),
            "vouchlens_report_get" => self.tool_report_get(args),
            "vouchlens_models_list" => self.tool_models_list(),
            "vouchlens_models_download" => self.tool_models_download(args),
            _ => err_tool(format!("未知工具：{}", name)),
        };
        let text = if out.is_error {
            out.structured.get("error").and_then(|e| e.as_str()).map(String::from)
                .unwrap_or_else(|| serde_json::to_string_pretty(&out.structured).unwrap_or_default())
        } else {
            serde_json::to_string_pretty(&out.structured).unwrap_or_default()
        };
        MCPToolOutput { is_error: out.is_error, text, structured: out.structured }
    }
}

fn ok_tool(structured: Value) -> MCPToolOutput { MCPToolOutput { is_error: false, text: String::new(), structured } }
fn err_tool(msg: String) -> MCPToolOutput {
    MCPToolOutput { is_error: true, text: msg.clone(), structured: json!({"error": msg}) }
}

fn ok_response(id: Value, result: Value) -> Value { json!({"jsonrpc": "2.0", "id": id, "result": result}) }
fn error_response(id: Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut err = json!({"code": code, "message": message});
    if let Some(d) = data { err["data"] = d; }
    json!({"jsonrpc": "2.0", "id": id, "error": err})
}
fn with_server_meta(mut result: Value, info: &Value) -> Value {
    result["_meta"] = json!({ META_SERVER_INFO: info });
    result
}
fn with_modern_cache(mut result: Value) -> Value {
    result["resultType"] = json!("complete");
    result["ttlMs"] = json!(60000);
    result["cacheScope"] = json!("private");
    result
}
fn resource_templates() -> Vec<Value> {
    vec![
        json!({"uriTemplate": "vouchlens://runs/{runId}/report", "name": "判定报告", "description": "某次判定的 report.md 原文（markdown）", "mimeType": "text/markdown"}),
        json!({"uriTemplate": "vouchlens://runs/{runId}/result", "name": "判定结果", "description": "某次判定的完整判定结果 JSON", "mimeType": "application/json"}),
    ]
}

impl MCPDispatcher {
    fn summary_of(run: &TestRun) -> Value {
        let mut passed = 0; let mut failed = 0; let mut uncertain = 0;
        for c in &run.checkpoints {
            match c.verdict { Verdict::Pass => passed += 1, Verdict::Fail => failed += 1, Verdict::Uncertain => uncertain += 1 }
        }
        json!({"passed": passed, "failed": failed, "uncertain": uncertain, "total": run.checkpoints.len()})
    }
    fn headline_of(run: &TestRun, summary: &Value) -> String {
        let total = summary["total"].as_i64().unwrap_or(0);
        let passed = summary["passed"].as_i64().unwrap_or(0);
        format!("{}（{}/{} 检查点通过）", run.overall.display(), passed, total)
    }
    fn run_to_judgement(&self, run: &TestRun, include_raw: bool) -> Value {
        let summary = Self::summary_of(run);
        let cps: Vec<Value> = run.checkpoints.iter().enumerate().map(|(i, c)| {
            let mut v = json!({
                "index": i, "name": c.name, "verdict": c.verdict.as_str(), "confidence": c.confidence,
                "rawConfidence": c.raw_confidence, "confidenceCalibrated": c.confidence_calibrated,
                "reason": c.reason, "evidence": c.evidence, "attempts": c.attempts
            });
            if include_raw { v["raw"] = json!(c.raw.clone().unwrap_or_default()); }
            v
        }).collect();
        let ev: Vec<Value> = run.evidence.iter().map(|e| json!({
            "id": e.id, "kind": e.kind, "label": e.label, "timeSec": e.time_sec, "path": e.path, "detail": e.detail
        })).collect();
        json!({
            "runId": run.id, "status": "completed", "verdict": run.overall.as_str(),
            "summary": summary, "headline": Self::headline_of(run, &summary),
            "title": if run.case_title.is_empty() { Value::Null } else { json!(run.case_title) },
            "source": run.source.clone().unwrap_or_else(|| "ui".into()),
            "client": run.client,
            "checkpoints": cps, "evidence": ev,
            "model": {"id": run.model_id, "displayName": run.model_name},
            "durationSec": run.duration_sec, "createdAt": run.started_at,
            "reportPath": run.report_path,
            "crossValidation": run.cross_validation
        })
    }
    fn live_to_judgement(&self, l: &LiveRun, include_raw: bool) -> Value {
        let run = l.result.clone().or_else(|| self.coord.get_run(&l.run_id));
        // 失败/取消的 run 可能在库里也没有
        if l.status == "completed" {
            if let Some(r) = run { return self.run_to_judgement(&r, include_raw); }
        }
        let run_ref = run.as_ref();
        let summary = run_ref.map(Self::summary_of).unwrap_or(json!({"passed":0,"failed":0,"uncertain":0,"total":0}));
        let cps: Vec<Value> = run_ref.map(|r| r.checkpoints.iter().enumerate().map(|(i, c)| {
            let mut v = json!({
                "index": i, "name": c.name, "verdict": c.verdict.as_str(), "confidence": c.confidence,
                "rawConfidence": c.raw_confidence, "confidenceCalibrated": c.confidence_calibrated,
                "reason": c.reason, "evidence": c.evidence, "attempts": c.attempts
            });
            if include_raw { v["raw"] = json!(c.raw.clone().unwrap_or_default()); }
            v
        }).collect()).unwrap_or_default();
        let ev: Vec<Value> = run_ref.map(|r| r.evidence.iter().map(|e| json!({
            "id": e.id, "kind": e.kind, "label": e.label, "timeSec": e.time_sec, "path": e.path, "detail": e.detail
        })).collect()).unwrap_or_default();
        let mut out = json!({
            "runId": l.run_id,
            "status": l.status,
            "verdict": run_ref.map(|r| json!(r.overall.as_str())).unwrap_or(Value::Null),
            "summary": summary,
            "headline": if l.status == "failed" || l.status == "cancelled" { l.error.clone().unwrap_or(l.progress.clone()) } else { l.progress.clone() },
            "title": if l.case_title.is_empty() { Value::Null } else { json!(l.case_title) },
            "source": run_ref.and_then(|r| r.source.clone()).unwrap_or_else(|| "mcp".into()),
            "client": run_ref.and_then(|r| r.client.clone()),
            "checkpoints": cps, "evidence": ev,
            "model": {"id": l.model_id, "displayName": catalog::preset(&l.model_id).map(|p| p.display_name).unwrap_or(&l.model_id)},
            "durationSec": run_ref.map(|r| r.duration_sec),
            "createdAt": l.started_at,
            "reportPath": run_ref.and_then(|r| r.report_path.clone()),
            "crossValidation": run_ref.and_then(|r| r.cross_validation.clone())
        });
        if matches!(l.status.as_str(), "queued" | "running") {
            out["next"] = json!({"tool": "vouchlens_run_wait", "arguments": {"runId": l.run_id, "wait_seconds": 30}});
        }
        out
    }
    fn judgement_for_run(&self, run_id: &str, include_raw: bool) -> Result<Value, String> {
        if let Some(l) = self.coord.live(run_id) {
            if l.status != "completed" && matches!(l.status.as_str(), "queued" | "running" | "failed" | "cancelled") {
                if let Some(r) = l.result.clone().or_else(|| self.coord.get_run(run_id)) {
                    if l.status == "completed" { return Ok(self.run_to_judgement(&r, include_raw)); }
                }
                return Ok(self.live_to_judgement(&l, include_raw));
            }
        }
        if let Some(r) = self.coord.get_run(run_id) {
            return Ok(self.run_to_judgement(&r, include_raw));
        }
        Err(format!("未找到判定：{}", run_id))
    }

    fn tool_status(&self) -> MCPToolOutput {
        let s = self.coord.settings();
        let alias = self.coord.engine_ready_alias();
        let engine_state = if alias.is_some() { "ready" } else { "idle" };
        let models: Vec<Value> = PRESETS.iter().map(|p| {
            let avail = p.is_available(&s);
            let dl = downloader::progress_of(p.id);
            let caps = capabilities_of(p);
            json!({
                "id": p.id, "displayName": p.display_name, "params": p.params,
                "capabilities": caps, "available": avail,
                "missingBytes": if avail { 0 } else { downloader::missing_bytes(p.id, &s) },
                "download": dl
            })
        }).collect();
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        // 普通判定（附件）不需要任何系统权限；只有「监视判定」流程在 macOS 需要屏幕录制权限。
        let screen_perm = if cfg!(target_os = "macos") { "required_for_monitor" }
            else if cfg!(target_os = "windows") { "not_required" }
            else { "tool_dependent" };
        ok_tool(json!({
            "appVersion": APP_VERSION, "platform": platform,
            "engine": {"state": engine_state, "modelId": alias, "port": s.port},
            "activeRun": Value::Null,
            "models": models,
            "permissions": {"microphone": "not_required", "screenRecording": screen_perm, "accessibility": "not_required"},
            "mcp": {"httpPort": crate::CONTROL_PORT, "stdio": "vouchlens-mcp"}
        }))
    }

    fn tool_judge(&self, args: &Value, client_info: Option<&Value>) -> MCPToolOutput {
        let expectation = args.get("expectation").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if expectation.is_empty() { return err_tool("expectation 必填且不能为空".into()); }
        // 标题留空：由模型在判定后自动总结（已有标题不覆盖）。
        let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let steps = args.get("steps").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let checkpoints: Option<Vec<String>> = args.get("checkpoints").and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect::<Vec<_>>())
            .filter(|v: &Vec<String>| !v.is_empty());
        let mut atts: Vec<Attachment> = Vec::new();
        if let Some(arr) = args.get("evidence").and_then(|v| v.as_array()) {
            for item in arr {
                let Some(path) = item.get("path").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else { continue; };
                let kind = AttachmentKind::from_ext(path).unwrap_or(AttachmentKind::Image);
                let mut a = Attachment::new(path, kind);
                a.note = item.get("note").and_then(|v| v.as_str()).unwrap_or("").to_string();
                atts.push(a);
            }
        }
        let s = self.coord.settings();
        let model = args.get("model").and_then(|v| v.as_str()).map(String::from).unwrap_or(s.default_model_id.clone());
        let wait_seconds = args.get("wait_seconds").and_then(|v| v.as_f64()).unwrap_or(20.0).clamp(0.0, 50.0) as u64;
        let mut tc = TestCase::new(&title, &steps, &expectation, atts);
        tc.checkpoints = checkpoints;
        let validation = match args.get("validation").map(ValidationPolicy::from_json) {
            Some(Ok(p)) => p,
            Some(Err(e)) => return err_tool(e),
            None => None,
        };
        let client = client_label(client_info);
        let run_id = match self.coord.submit_with_options(tc, &model, "mcp", client.as_deref(), validation) {
            Ok(id) => id,
            Err(e) => return err_tool(e),
        };
        let live = self.coord.wait_run(&run_id, Duration::from_secs(wait_seconds));
        ok_tool(self.live_to_judgement(&live, false))
    }

    fn tool_judge_batch(&self, args: &Value, client_info: Option<&Value>) -> MCPToolOutput {
        let Some(cases_val) = args.get("cases").and_then(|v| v.as_array()) else {
            return err_tool("cases 必填且必须是数组".into());
        };
        if cases_val.is_empty() { return err_tool("cases 不能为空".into()); }
        if cases_val.len() > crate::batch::MAX_BATCH_CASES {
            return err_tool(format!("cases 最多 {} 条", crate::batch::MAX_BATCH_CASES));
        }
        let s = self.coord.settings();
        let model = args.get("model").and_then(|v| v.as_str()).map(String::from).unwrap_or(s.default_model_id.clone());
        let parallel = args.get("parallel").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
        if parallel == 0 || parallel > crate::batch::MAX_BATCH_PARALLEL {
            return err_tool(format!("parallel 必须在 1..={} 之间", crate::batch::MAX_BATCH_PARALLEL));
        }
        let validation = match args.get("validation").map(ValidationPolicy::from_json) {
            Some(Ok(p)) => p,
            Some(Err(e)) => return err_tool(e),
            None => None,
        };
        let mut cases: Vec<TestCase> = Vec::new();
        for (i, c) in cases_val.iter().enumerate() {
            let expectation = c.get("expectation").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            if expectation.is_empty() { return err_tool(format!("cases[{}].expectation 必填", i)); }
            let title = c.get("title").and_then(|v| v.as_str()).map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty()).unwrap_or_else(|| format!("MCP 批量判定 {}", i + 1));
            let steps = c.get("steps").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let checkpoints: Option<Vec<String>> = c.get("checkpoints").and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect::<Vec<_>>())
                .filter(|v: &Vec<String>| !v.is_empty());
            let mut tc = TestCase::new(&title, &steps, &expectation, parse_evidence_value(c));
            tc.checkpoints = checkpoints;
            cases.push(tc);
        }
        let wait_seconds = args.get("wait_seconds").and_then(|v| v.as_f64()).unwrap_or(20.0).clamp(0.0, 50.0) as u64;
        let client = client_label(client_info);
        let run_ids = match self.coord.submit_batch(cases, &model, "mcp", client.as_deref(), parallel, validation) {
            Ok(ids) => ids,
            Err(e) => return err_tool(e),
        };
        let deadline = Instant::now() + Duration::from_secs(wait_seconds);
        let mut results: Vec<Value> = Vec::new();
        let mut completed = 0usize;
        for id in &run_ids {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let live = self.coord.wait_run(id, remaining);
            if matches!(live.status.as_str(), "completed" | "failed" | "cancelled") { completed += 1; }
            results.push(self.live_to_judgement(&live, false));
        }
        let all_done = completed == run_ids.len();
        let mut out = json!({
            "status": if all_done { "completed" } else { "running" },
            "count": run_ids.len(),
            "completed": completed,
            "parallel": parallel,
            "runIds": run_ids,
            "results": results
        });
        if !all_done {
            out["next"] = json!({
                "tool": "vouchlens_run_wait",
                "arguments": {"runId": run_ids[completed.min(run_ids.len().saturating_sub(1))], "wait_seconds": 30},
                "hint": "按 runIds 逐个调用 vouchlens_run_wait / vouchlens_run_get"
            });
        }
        ok_tool(out)
    }

    fn tool_consistency(&self, args: &Value, client_info: Option<&Value>) -> MCPToolOutput {
        let wait_seconds = args.get("wait_seconds").and_then(|v| v.as_f64()).unwrap_or(20.0).clamp(0.0, 50.0) as u64;
        // Analyze an existing set of repeat run IDs without starting new model calls.
        if let Some(ids_val) = args.get("runIds").and_then(|v| v.as_array()) {
            let ids: Vec<String> = ids_val.iter().filter_map(|v| v.as_str().map(String::from)).collect();
            if ids.is_empty() { return err_tool("runIds 不能为空".into()); }
            return ok_tool(self.consistency_output(&ids, None));
        }
        let expectation = args.get("expectation").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if expectation.is_empty() { return err_tool("expectation 必填（或传 runIds 分析已有重复运行）".into()); }
        let repeats = args.get("repeats").and_then(|v| v.as_u64()).unwrap_or(3) as usize;
        if !(2..=5).contains(&repeats) { return err_tool("repeats 必须在 2..=5 之间".into()); }
        let base_title = args.get("title").and_then(|v| v.as_str()).unwrap_or("MCP 一致性检查").trim().to_string();
        let base_title = if base_title.is_empty() { "MCP 一致性检查".to_string() } else { base_title };
        let steps = args.get("steps").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let checkpoints: Option<Vec<String>> = args.get("checkpoints").and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect::<Vec<_>>())
            .filter(|v: &Vec<String>| !v.is_empty());
        let atts = parse_evidence_value(args);
        let s = self.coord.settings();
        let model = args.get("model").and_then(|v| v.as_str()).map(String::from).unwrap_or(s.default_model_id.clone());
        let validation = match args.get("validation").map(ValidationPolicy::from_json) {
            Some(Ok(p)) => p,
            Some(Err(e)) => return err_tool(e),
            None => None,
        };
        let mut cases = Vec::new();
        for i in 0..repeats {
            let mut tc = TestCase::new(&format!("{}（一致性 {}/{}）", base_title, i + 1, repeats), &steps, &expectation, atts.clone());
            tc.checkpoints = checkpoints.clone();
            cases.push(tc);
        }
        let client = client_label(client_info);
        let run_ids = match self.coord.submit_batch(cases, &model, "mcp", client.as_deref(), 1, validation) {
            Ok(ids) => ids,
            Err(e) => return err_tool(e),
        };
        let deadline = Instant::now() + Duration::from_secs(wait_seconds);
        for id in &run_ids {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let _ = self.coord.wait_run(id, remaining);
        }
        let mut out = self.consistency_output(&run_ids, Some(repeats));
        out["status"] = if out["completed"].as_u64().unwrap_or(0) as usize == run_ids.len() { json!("completed") } else { json!("running") };
        if out["status"] == "running" {
            out["next"] = json!({"tool": "vouchlens_consistency", "arguments": {"runIds": run_ids, "wait_seconds": 30}});
        }
        ok_tool(out)
    }

    fn consistency_output(&self, run_ids: &[String], planned_repeats: Option<usize>) -> Value {
        let mut runs: Vec<TestRun> = Vec::new();
        let mut states: Vec<Value> = Vec::new();
        for id in run_ids {
            let live = self.coord.live(id);
            let run = live.as_ref().and_then(|l| l.result.clone()).or_else(|| self.coord.get_run(id));
            let status = live.as_ref().map(|l| l.status.clone()).unwrap_or_else(|| if run.is_some() { "completed".into() } else { "unknown".into() });
            if let Some(r) = &run { runs.push(r.clone()); }
            states.push(json!({"runId": id, "status": status, "verdict": run.as_ref().map(|r| r.overall.as_str())}));
        }
        let report = if runs.is_empty() { Value::Null } else { serde_json::to_value(crate::consistency::analyze(&runs)).unwrap_or(Value::Null) };
        json!({
            "runIds": run_ids,
            "repeats": planned_repeats.unwrap_or(run_ids.len()),
            "completed": runs.len(),
            "runs": states,
            "consistency": report
        })
    }

    fn tool_run_wait(&self, args: &Value) -> MCPToolOutput {
        let Some(run_id) = args.get("runId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            return err_tool("runId 必填".into());
        };
        let wait_seconds = args.get("wait_seconds").and_then(|v| v.as_f64()).unwrap_or(30.0).clamp(0.0, 55.0) as u64;
        let live = self.coord.wait_run(run_id, Duration::from_secs(wait_seconds));
        ok_tool(self.live_to_judgement(&live, false))
    }

    fn tool_run_get(&self, args: &Value) -> MCPToolOutput {
        let Some(run_id) = args.get("runId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            return err_tool("runId 必填".into());
        };
        let include_raw = args.get("include_raw").and_then(|v| v.as_bool()).unwrap_or(false);
        match self.judgement_for_run(run_id, include_raw) {
            Ok(v) => ok_tool(v),
            Err(e) => err_tool(e),
        }
    }

    fn tool_run_cancel(&self, args: &Value) -> MCPToolOutput {
        let Some(run_id) = args.get("runId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            return err_tool("runId 必填".into());
        };
        let status = self.coord.cancel(run_id);
        ok_tool(json!({"runId": run_id, "status": status}))
    }

    fn tool_history_list(&self, args: &Value) -> MCPToolOutput {
        let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(20).clamp(1, 100) as usize;
        let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let verdict = args.get("verdict").and_then(|v| v.as_str()).map(String::from);
        let model = args.get("model").and_then(|v| v.as_str()).map(String::from);
        let source = args.get("source").and_then(|v| v.as_str()).map(String::from);
        let since = args.get("since").and_then(|v| v.as_str()).map(String::from);
        let mut runs = self.coord.history_runs();
        runs.retain(|r| {
            if let Some(v) = &verdict { if r.overall.as_str() != v { return false; } }
            if let Some(m) = &model { if &r.model_id != m { return false; } }
            if let Some(src) = &source { if r.source.as_deref().unwrap_or("ui") != src { return false; } }
            if let Some(since) = &since {
                if let (Ok(t), Ok(s)) = (chrono::DateTime::parse_from_rfc3339(&r.started_at), chrono::DateTime::parse_from_rfc3339(since)) {
                    if t < s { return false; }
                }
            }
            true
        });
        let total = runs.len();
        let items: Vec<Value> = runs.into_iter().skip(offset).take(limit).map(|r| {
            let summary = Self::summary_of(&r);
            let headline = Self::headline_of(&r, &summary);
            json!({
                "runId": r.id, "title": if r.case_title.is_empty() { "（未命名）".to_string() } else { r.case_title.clone() },
                "verdict": r.overall.as_str(), "modelId": r.model_id, "createdAt": r.started_at,
                "durationSec": r.duration_sec, "source": r.source.unwrap_or_else(|| "ui".into()),
                "client": r.client, "headline": headline, "reportPath": r.report_path, "summary": summary
            })
        }).collect();
        ok_tool(json!({"total": total, "limit": limit, "offset": offset, "items": items}))
    }

    fn tool_report_get(&self, args: &Value) -> MCPToolOutput {
        let Some(run_id) = args.get("runId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            return err_tool("runId 必填".into());
        };
        let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("markdown");
        let Some(run) = self.coord.get_run(run_id) else { return err_tool(format!("未找到判定：{}", run_id)); };
        let (content, path) = if format == "json" {
            (serde_json::to_string_pretty(&run).unwrap_or_default(), run.report_path.clone())
        } else {
            let path = run.report_path.clone();
            let text = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
            if text.is_empty() { return err_tool("报告文件不存在或为空".into()); }
            (text, path)
        };
        let bytes = content.as_bytes().len();
        MCPToolOutput {
            is_error: false,
            text: content,
            structured: json!({"runId": run_id, "format": format, "path": path, "bytes": bytes}),
        }
    }

    fn tool_models_list(&self) -> MCPToolOutput {
        let s = self.coord.settings();
        let models: Vec<Value> = PRESETS.iter().map(|p| {
            let lm = downloader::link_model(p.id);
            let avail = p.is_available(&s);
            let files: Vec<Value> = lm.as_ref().map(|m| m.files.iter().map(|f| {
                let fp = s.models_root_path().join(&f.path);
                let present = fp.is_file();
                let size_ok = std::fs::metadata(&fp).map(|md| md.len() == f.bytes).unwrap_or(false);
                json!({"path": f.path, "role": f.role, "bytes": f.bytes, "present": present, "sizeOK": size_ok})
            }).collect()).unwrap_or_default();
            let total_bytes = lm.as_ref().map(|m| m.total_bytes).unwrap_or_else(|| {
                // qwen3.5-4b 不在清单：按实际文件大小
                let a = std::fs::metadata(p.model_path(&s)).map(|m| m.len()).unwrap_or(0);
                let b = std::fs::metadata(p.mmproj_path(&s)).map(|m| m.len()).unwrap_or(0);
                a + b
            });
            json!({
                "id": p.id, "displayName": p.display_name, "params": p.params,
                "quant": lm.as_ref().and_then(|m| m.quant.clone()),
                "capabilities": capabilities_of(p),
                "license": lm.as_ref().and_then(|m| m.license.clone()),
                "repo": lm.as_ref().and_then(|m| m.repo.clone()),
                "totalBytes": total_bytes, "available": avail,
                "missingBytes": if avail { 0 } else if lm.is_some() { downloader::missing_bytes(p.id, &s) } else { total_bytes },
                "downloadable": lm.is_some(), "files": files,
                "download": downloader::progress_of(p.id)
            })
        }).collect();
        ok_tool(json!({
            "modelsRoot": s.models_root,
            "linkFile": Value::Null,
            "activeDownloadModelId": downloader::active_download_model_id(),
            "models": models
        }))
    }

    fn tool_models_download(&self, args: &Value) -> MCPToolOutput {
        let Some(model_id) = args.get("modelId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            return err_tool("modelId 必填".into());
        };
        let settings = self.coord.settings();
        match downloader::start_download(model_id, settings) {
            Ok(p) => ok_tool(serde_json::to_value(&p).unwrap_or_else(|_| json!({}))),
            Err(e) => {
                if let Some(p) = downloader::progress_of(model_id) {
                    if e.contains("download_in_progress") { return ok_tool(serde_json::to_value(&p).unwrap_or_else(|_| json!({}))); }
                }
                err_tool(e)
            }
        }
    }

    pub fn models_list_value(&self) -> Value { self.tool_models_list().structured }
}

fn client_label(client_info: Option<&Value>) -> Option<String> {
    client_info.map(|ci| {
        let name = ci.get("name").and_then(|v| v.as_str()).unwrap_or("mcp");
        let ver = ci.get("version").and_then(|v| v.as_str()).unwrap_or("");
        if ver.is_empty() { name.to_string() } else { format!("{}/{}", name, ver) }
    })
}

fn parse_evidence_value(args: &Value) -> Vec<Attachment> {
    let mut atts: Vec<Attachment> = Vec::new();
    if let Some(arr) = args.get("evidence").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(path) = item.get("path").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else { continue; };
            let kind = AttachmentKind::from_ext(path).unwrap_or(AttachmentKind::Image);
            let mut a = Attachment::new(path, kind);
            a.note = item.get("note").and_then(|v| v.as_str()).unwrap_or("").to_string();
            atts.push(a);
        }
    }
    atts
}

fn capabilities_of(p: &catalog::ModelPreset) -> Vec<&'static str> {
    let mut v = vec!["text", "image"];
    if p.supports_audio { v.push("audio"); }
    if p.supports_video { v.push("video"); }
    v
}

fn tools() -> Value {
    let evidence_input = json!({
        "type": "array", "maxItems": 12, "description": "证据文件列表（本机绝对路径）",
        "items": {"type": "object", "required": ["path"], "properties": {
            "path": {"type": "string", "description": "本机绝对路径：图片 / 音频 / 视频"},
            "note": {"type": "string", "description": "这条证据的说明（可选）"}
        }}
    });
    let judgement_output = json!({
        "type": "object", "properties": {
            "runId": {"type": "string"},
            "status": {"type": "string", "enum": ["queued","running","completed","failed","cancelled"]},
            "verdict": {"type": ["string","null"], "enum": ["pass","fail","uncertain",null]},
            "summary": {"type": "object", "properties": {"passed":{"type":"integer"},"failed":{"type":"integer"},"uncertain":{"type":"integer"},"total":{"type":"integer"}}},
            "headline": {"type": ["string","null"]},
            "title": {"type": ["string","null"]},
            "source": {"type": "string", "enum": ["ui","mcp","cli"]},
            "client": {"type": ["string","null"]},
            "checkpoints": {"type": "array", "items": {"type": "object", "properties": {
                "index":{"type":"integer"},"name":{"type":"string"},"verdict":{"type":"string","enum":["pass","fail","uncertain"]},
                "confidence":{"type":["number","null"]},"rawConfidence":{"type":["number","null"]},
                "confidenceCalibrated":{"type":"boolean"},
                "reason":{"type":"string"},"evidence":{"type":"array","items":{"type":"string"}},
                "attempts":{"type":"integer"},"raw":{"type":"string"}
            }}},
            "evidence": {"type": "array", "items": {"type": "object", "properties": {
                "id":{"type":"string"},"kind":{"type":"string"},"label":{"type":"string"},"timeSec":{"type":["number","null"]},
                "path":{"type":["string","null"]},"detail":{"type":["string","null"]}
            }}},
            "model": {"type": "object", "properties": {"id":{"type":"string"},"displayName":{"type":"string"}}},
            "durationSec": {"type": ["number","null"]},
            "createdAt": {"type": "string"},
            "reportPath": {"type": ["string","null"]},
            "crossValidation": {"type": ["object","null"]},
            "next": {"type": "object", "properties": {"tool":{"type":"string"},"arguments":{"type":"object"}}}
        }
    });
    let ann = |title: &str, ro: bool, destructive: bool, idem: bool, open: bool| json!({
        "title": title, "readOnlyHint": ro, "destructiveHint": destructive, "idempotentHint": idem, "openWorldHint": open
    });
    json!([
        {
            "name": "vouchlens_status", "title": "VouchLens 状态",
            "description": "查看 VouchLens 当前状态：引擎是否就绪、各模型是否已下载、权限状态、正在运行的判定。只读、无副作用、不弹窗；调用其它工具前建议先调它确认可用模型与忙碌状态。",
            "inputSchema": {"type": "object", "properties": {}},
            "outputSchema": {"type": "object"},
            "annotations": ann("VouchLens 状态", true, false, true, false)
        },
        {
            "name": "vouchlens_judge", "title": "发起判定",
            "description": "对一次软件测试做多模态判定：按期望结果逐检查点给出 通过/不通过/存疑，并给出理由与证据。传入期望结果与证据文件绝对路径（图片/音频/视频），用本机 ≤4B 模型判定。默认同步等 20 秒；排队或未完成会返回 runId，用 vouchlens_run_wait 继续等。",
            "inputSchema": {"type": "object", "required": ["expectation"], "additionalProperties": false, "properties": {
                "title": {"type": "string", "maxLength": 120, "description": "这次判定的名字（可选；留空时由模型根据期望结果自动总结标题）"},
                "expectation": {"type": "string", "minLength": 1, "maxLength": 4000, "description": "期望结果（判定依据，必填）。可写多条（编号或分行），会自动拆成检查点"},
                "steps": {"type": "string", "maxLength": 4000, "description": "操作步骤或补充上下文（可选）"},
                "checkpoints": {"type": "array", "maxItems": 12, "items": {"type": "string"}, "description": "可选：自己列检查点；不传则由 VouchLens 从期望结果拆"},
                "evidence": evidence_input,
                "model": {"type": "string", "enum": ["qwen3-vl-4b","lfm3-omni-2b","qwen3.5-4b"], "description": "不传用设置里的默认模型。看图/截图优先 qwen3-vl-4b（视觉最准）；音频、带声音的录屏优先 lfm3-omni-2b"},
                "validation": {"type": "object", "description": "可选多模型交叉验证策略", "properties": {
                    "mode": {"type": "string", "enum": ["off","require_all","escalate_on_disagreement"]},
                    "models": {"type": "array", "items": {"type": "string", "enum": ["qwen3-vl-4b","lfm3-omni-2b","qwen3.5-4b"]}},
                    "escalationModel": {"type": "string", "enum": ["qwen3-vl-4b","lfm3-omni-2b","qwen3.5-4b"]}
                }},
                "wait_seconds": {"type": "number", "minimum": 0, "maximum": 50, "default": 20, "description": "最多同步等多少秒；超时返回 running 和 next 提示"}
            }},
            "outputSchema": judgement_output.clone(),
            "annotations": ann("发起判定", false, false, false, false)
        },
        {
            "name": "vouchlens_judge_batch", "title": "批量发起判定",
            "description": "一次提交多个测试用例（每个用例可带多个检查点和多个证据文件）批量判定。parallel 控制同步工作线程数（1-4，默认 1，内存小请保持 1；parallel>1 时批次内需同一模型）。未完成时按返回的 runIds 用 vouchlens_run_wait / vouchlens_run_get 继续等。",
            "inputSchema": {"type": "object", "required": ["cases"], "additionalProperties": false, "properties": {
                "cases": {"type": "array", "minItems": 1, "maxItems": 128, "items": {"type": "object", "required": ["expectation"], "additionalProperties": false, "properties": {
                    "title": {"type": "string", "maxLength": 120},
                    "expectation": {"type": "string", "minLength": 1, "maxLength": 4000},
                    "steps": {"type": "string", "maxLength": 4000},
                    "checkpoints": {"type": "array", "maxItems": 12, "items": {"type": "string"}},
                    "evidence": evidence_input
                }}},
                "model": {"type": "string", "enum": ["qwen3-vl-4b","lfm3-omni-2b","qwen3.5-4b"], "description": "整批共用模型；不传用默认模型"},
                "parallel": {"type": "integer", "minimum": 1, "maximum": 4, "default": 1, "description": "并发工作线程数；内存小于 4GB 建议保持 1"},
                "validation": {"type": "object", "properties": {
                    "mode": {"type": "string", "enum": ["off","require_all","escalate_on_disagreement"]},
                    "models": {"type": "array", "items": {"type": "string"}},
                    "escalationModel": {"type": "string"}
                }},
                "wait_seconds": {"type": "number", "minimum": 0, "maximum": 50, "default": 20}
            }},
            "outputSchema": {"type": "object", "properties": {
                "status": {"type": "string"}, "count": {"type": "integer"}, "completed": {"type": "integer"},
                "parallel": {"type": "integer"}, "runIds": {"type": "array", "items": {"type": "string"}},
                "results": {"type": "array", "items": judgement_output},
                "next": {"type": "object"}
            }},
            "annotations": ann("批量发起判定", false, false, false, false)
        },
        {
            "name": "vouchlens_consistency", "title": "稳定性/一致性检查",
            "description": "对同一用例和同一证据重复判定 2-5 次，量化整体与各检查点的判定一致率、熵和分歧点。传 expectation 发起新重复运行；传 runIds 只分析已有重复运行，不重新推理。",
            "inputSchema": {"type": "object", "additionalProperties": false, "properties": {
                "expectation": {"type": "string", "maxLength": 4000},
                "title": {"type": "string", "maxLength": 120},
                "steps": {"type": "string", "maxLength": 4000},
                "checkpoints": {"type": "array", "maxItems": 12, "items": {"type": "string"}},
                "evidence": evidence_input,
                "model": {"type": "string", "enum": ["qwen3-vl-4b","lfm3-omni-2b","qwen3.5-4b"]},
                "repeats": {"type": "integer", "minimum": 2, "maximum": 5, "default": 3},
                "runIds": {"type": "array", "items": {"type": "string"}},
                "validation": {"type": "object"},
                "wait_seconds": {"type": "number", "minimum": 0, "maximum": 50, "default": 20}
            }},
            "outputSchema": {"type": "object"},
            "annotations": ann("稳定性检查", false, false, false, false)
        },
        {
            "name": "vouchlens_run_wait", "title": "等待判定",
            "description": "阻塞等待某个 runId 的判定完成或超时（最多 55 秒，默认 30）。返回与 vouchlens_judge 完成时相同的 JudgementResult；未完成时再调一次继续等。",
            "inputSchema": {"type": "object", "required": ["runId"], "additionalProperties": false, "properties": {
                "runId": {"type": "string"}, "wait_seconds": {"type": "number", "minimum": 0, "maximum": 55, "default": 30}
            }},
            "outputSchema": judgement_output.clone(),
            "annotations": ann("等待判定", true, false, true, false)
        },
        {
            "name": "vouchlens_run_get", "title": "查看判定",
            "description": "按 runId 立即查看一次判定（排队中/运行中/已完成/失败/已取消均可，也可查历史里界面手动跑的）。include_raw=true 时每个检查点附带模型原始输出。",
            "inputSchema": {"type": "object", "required": ["runId"], "additionalProperties": false, "properties": {
                "runId": {"type": "string"}, "include_raw": {"type": "boolean", "default": false}
            }},
            "outputSchema": judgement_output.clone(),
            "annotations": ann("查看判定", true, false, true, false)
        },
        {
            "name": "vouchlens_run_cancel", "title": "取消判定",
            "description": "取消一个排队中或运行中的判定（与界面「取消」同一套：断开请求，必要时停引擎）。已完成/失败/已取消的返回 not_running，不会改动。",
            "inputSchema": {"type": "object", "required": ["runId"], "additionalProperties": false, "properties": {"runId": {"type": "string"}}},
            "outputSchema": {"type": "object", "properties": {"runId": {"type": "string"}, "status": {"type": "string", "enum": ["cancelling","cancelled","not_running"]}}},
            "annotations": ann("取消判定", false, true, true, false)
        },
        {
            "name": "vouchlens_history_list", "title": "判定记录列表",
            "description": "分页列出历史判定记录（新的在前）。可按 verdict、model、source、since 过滤。",
            "inputSchema": {"type": "object", "additionalProperties": false, "properties": {
                "limit": {"type": "integer", "default": 20, "minimum": 1, "maximum": 100},
                "offset": {"type": "integer", "default": 0, "minimum": 0},
                "verdict": {"type": "string", "enum": ["pass","fail","uncertain"]},
                "model": {"type": "string"}, "source": {"type": "string", "enum": ["ui","mcp"]},
                "since": {"type": "string"}
            }},
            "outputSchema": {"type": "object"},
            "annotations": ann("判定记录列表", true, false, true, false)
        },
        {
            "name": "vouchlens_report_get", "title": "获取报告",
            "description": "获取某次判定的完整报告。format=markdown（默认）返回 report.md 原文；format=json 返回完整结构化判定结果（含原始输出）。",
            "inputSchema": {"type": "object", "required": ["runId"], "additionalProperties": false, "properties": {
                "runId": {"type": "string"}, "format": {"type": "string", "enum": ["markdown","json"], "default": "markdown"}
            }},
            "outputSchema": {"type": "object", "properties": {
                "runId": {"type": "string"}, "format": {"type": "string"}, "path": {"type": ["string","null"]}, "bytes": {"type": "integer"}
            }},
            "annotations": ann("获取报告", true, false, true, false)
        },
        {
            "name": "vouchlens_models_list", "title": "模型列表",
            "description": "列出本机判定模型：是否已下载/就绪、文件字节数、能力（text/image/audio/video）、许可、仓库、下载进度。",
            "inputSchema": {"type": "object", "properties": {}},
            "outputSchema": {"type": "object"},
            "annotations": ann("模型列表", true, false, true, false)
        },
        {
            "name": "vouchlens_models_download", "title": "下载模型",
            "description": "按 Resources/model_link.json 里的链接下载指定模型（断点续传，完成后校验字节数 + SHA-256，失败自动换下一个源）。已就绪直接返回 ready；正在下返回同一进度；别的模型正在下返回 download_in_progress。进度可用 vouchlens_models_list 轮询。",
            "inputSchema": {"type": "object", "required": ["modelId"], "additionalProperties": false, "properties": {
                "modelId": {"type": "string", "description": "如 qwen3-vl-4b / lfm3-omni-2b（见 vouchlens_models_list）"}
            }},
            "outputSchema": {"type": "object", "properties": {
                "modelId": {"type": "string"}, "state": {"type": "string", "enum": ["downloading","verifying","ready","failed"]},
                "fileIndex": {"type": "integer"}, "fileCount": {"type": "integer"}, "currentFile": {"type": "string"},
                "downloadedBytes": {"type": "integer"}, "totalBytes": {"type": "integer"}, "percent": {"type": "number"},
                "speedBps": {"type": "number"}, "error": {"type": ["string","null"]}
            }},
            "annotations": ann("下载模型", false, false, true, true)
        }
    ])
}

/// HTTP /mcp 对现代协议要求的请求头校验。headers 的 key 需已转小写。
pub fn validate_mcp_http_headers(body: &Value, headers: &std::collections::HashMap<String, String>) -> Option<(i64, String)> {
    let Some(method) = body.get("method").and_then(|m| m.as_str()) else { return None; };
    let params = body.get("params").cloned().unwrap_or_else(|| json!({}));
    let h_method = match headers.get("mcp-method") { Some(v) if !v.is_empty() => v, _ => return Some((-32020, "Missing required header: Mcp-Method".into())) };
    if h_method != method { return Some((-32020, format!("Header Mcp-Method ({}) does not match body method ({})", h_method, method))); }
    if method == "tools/call" || method == "resources/read" {
        let expected = if method == "tools/call" { params.get("name").and_then(|v| v.as_str()).unwrap_or("") } else { params.get("uri").and_then(|v| v.as_str()).unwrap_or("") };
        let h_name = match headers.get("mcp-name") { Some(v) if !v.is_empty() => v, _ => return Some((-32020, "Missing required header: Mcp-Name".into())) };
        if h_name != expected {
            return Some((-32020, format!("Header Mcp-Name ({}) does not match {} ({})", h_name, if method == "tools/call" { "params.name" } else { "params.uri" }, expected)));
        }
    }
    let pv = match headers.get("mcp-protocol-version") { Some(v) if !v.is_empty() => v, _ => return Some((-32020, "Missing required header: MCP-Protocol-Version".into())) };
    if !SUPPORTED_VERSIONS.contains(&pv.as_str()) { return Some((-32022, format!("Unsupported protocol version: {}", pv))); }
    None
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_list_matches_registry_and_has_new_capabilities() {
        let t = tools();
        let arr = t.as_array().cloned().unwrap_or_else(|| t["tools"].as_array().cloned().unwrap_or_default());
        let names: Vec<&str> = arr.iter().filter_map(|x| x["name"].as_str()).collect();
        assert_eq!(names, TOOL_NAMES);
        assert!(names.contains(&"vouchlens_judge_batch"));
        assert!(names.contains(&"vouchlens_consistency"));
        let judge = arr.iter().find(|x| x["name"] == "vouchlens_judge").unwrap();
        assert!(judge["inputSchema"]["properties"].get("validation").is_some());
        assert!(judge["inputSchema"]["properties"]["checkpoints"]["maxItems"] == 12);
        let batch = arr.iter().find(|x| x["name"] == "vouchlens_judge_batch").unwrap();
        assert_eq!(batch["inputSchema"]["properties"]["parallel"]["maximum"], 4);
        assert!(batch["inputSchema"]["properties"]["cases"]["items"]["properties"].get("evidence").is_some());
        let cons = arr.iter().find(|x| x["name"] == "vouchlens_consistency").unwrap();
        assert!(cons["inputSchema"]["properties"].get("repeats").is_some());
        assert!(cons["inputSchema"]["properties"].get("runIds").is_some());
    }
}
