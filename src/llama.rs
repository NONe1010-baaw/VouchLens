use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum LlamaError {
    Http(u16, String),
    BadResponse(String),
    EmptyOutput,
    Transport(String),
}
impl std::fmt::Display for LlamaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(code, body) => write!(f, "模型服务返回 {}：{}", code, body.chars().take(300).collect::<String>()),
            Self::BadResponse(s) => write!(f, "模型服务响应格式异常：{}", s),
            Self::EmptyOutput => write!(f, "模型没有输出内容"),
            Self::Transport(s) => write!(f, "无法连接模型服务：{}", s),
        }
    }
}
impl std::error::Error for LlamaError {}

#[derive(Clone)]
pub struct LlamaClient { pub port: u16 }
impl LlamaClient {
    pub fn new(port: u16) -> Self { Self { port } }
    fn base(&self) -> String { format!("http://127.0.0.1:{}", self.port) }

    pub fn models(&self, timeout: Duration) -> Result<Vec<String>, LlamaError> {
        let client = reqwest::blocking::Client::builder().timeout(timeout).no_proxy().build()
            .map_err(|e| LlamaError::Transport(e.to_string()))?;
        let resp = client.get(format!("{}/v1/models", self.base())).send().map_err(|e| LlamaError::Transport(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp.text().unwrap_or_default();
        if status != 200 { return Err(LlamaError::Http(status, text)); }
        let v: Value = serde_json::from_str(&text).map_err(|_| LlamaError::BadResponse("invalid json".into()))?;
        let arr = v.get("data").and_then(|d| d.as_array()).ok_or_else(|| LlamaError::BadResponse("missing data".into()))?;
        Ok(arr.iter().filter_map(|m| m.get("id").and_then(|s| s.as_str()).map(String::from)).collect())
    }

    pub fn chat(&self, messages: Value, max_tokens: u32, temperature: f64,
                template_kwargs: Option<Value>, timeout: Duration) -> Result<String, LlamaError> {
        let client = reqwest::blocking::Client::builder().timeout(timeout).no_proxy().build()
            .map_err(|e| LlamaError::Transport(e.to_string()))?;
        let mut payload = json!({
            "model": "local",
            "messages": messages,
            "max_tokens": max_tokens,
            "temperature": temperature,
            "stream": false
        });
        if let Some(kw) = template_kwargs { payload["chat_template_kwargs"] = kw; }
        let resp = client.post(format!("{}/v1/chat/completions", self.base())).json(&payload).send()
            .map_err(|e| LlamaError::Transport(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp.text().unwrap_or_default();
        if status != 200 { return Err(LlamaError::Http(status, text)); }
        let v: Value = serde_json::from_str(&text).map_err(|_| LlamaError::BadResponse("invalid json".into()))?;
        let first = v.get("choices").and_then(|c| c.as_array()).and_then(|a| a.first())
            .ok_or_else(|| LlamaError::BadResponse("missing choices".into()))?;
        if let Some(msg) = first.get("message") {
            if let Some(content) = msg.get("content") {
                if let Some(s) = content.as_str() {
                    if !s.trim().is_empty() { return Ok(s.to_string()); }
                } else if let Some(arr) = content.as_array() {
                    let joined: String = arr.iter().filter_map(|p| p.get("text").and_then(|t| t.as_str())).collect();
                    if !joined.is_empty() { return Ok(joined); }
                }
            }
        }
        if let Some(t) = first.get("text").and_then(|t| t.as_str()) {
            if !t.is_empty() { return Ok(t.to_string()); }
        }
        Err(LlamaError::EmptyOutput)
    }

    pub fn text_part(text: &str) -> Value { json!({"type":"text","text":text}) }
    pub fn image_part(data_url: &str) -> Value { json!({"type":"image_url","image_url":{"url":data_url}}) }
    pub fn audio_part(wav_base64: &str) -> Value { json!({"type":"input_audio","input_audio":{"data":wav_base64,"format":"wav"}}) }
    pub fn video_part(data_url: &str) -> Value { json!({"type":"video_url","video_url":{"url":data_url}}) }
}
