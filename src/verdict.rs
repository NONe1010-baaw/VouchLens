use crate::models::Verdict;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedVerdict {
    pub verdict: Verdict,
    pub reason: String,
    pub evidence: Vec<String>,
    pub confidence: Option<f64>,
}

pub fn parse(text: &str) -> Option<ParsedVerdict> {
    let stripped = strip_fence(text);
    let json_text = extract_json_object(&stripped)
        .or_else(|| extract_json_object(&repair_unterminated_string(&stripped)))?;
    let obj = decode_object(&json_text)
        .or_else(|| decode_object(&repair_unterminated_string(&json_text)))?;
    let raw_verdict = obj.get("verdict").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    let verdict = map_verdict(&raw_verdict)?;
    let reason = obj.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let mut evidence: Vec<String> = Vec::new();
    match obj.get("evidence") {
        Some(Value::Array(arr)) => for v in arr {
            if let Some(s) = v.as_str() { let t = s.trim(); if !t.is_empty() { evidence.push(t.to_string()); } }
        },
        Some(Value::String(s)) if !s.is_empty() => evidence.push(s.clone()),
        _ => {}
    }
    let confidence = match obj.get("confidence") {
        Some(Value::Number(n)) => n.as_f64().map(|c| c.clamp(0.0, 1.0)),
        Some(Value::String(s)) => s.parse::<f64>().ok().map(|c| c.clamp(0.0, 1.0)),
        _ => None,
    };
    Some(ParsedVerdict {
        verdict,
        reason: if reason.is_empty() { "（模型未给出理由）".into() } else { reason },
        evidence,
        confidence,
    })
}

pub fn repair_unterminated_string(json: &str) -> String {
    let mut in_string = false;
    let mut escaped = false;
    for ch in json.chars() {
        if in_string {
            if escaped { escaped = false; }
            else if ch == '\\' { escaped = true; }
            else if ch == '"' { in_string = false; }
        } else if ch == '"' { in_string = true; }
    }
    if !in_string { return json.to_string(); }
    let trimmed = json.trim();
    if let Some(stripped) = trimmed.strip_suffix('}') { format!("{}\"}}", stripped) } else { format!("{}\"}}", trimmed) }
}

fn decode_object(json: &str) -> Option<Value> {
    serde_json::from_str::<Value>(json).ok().filter(|v| v.is_object())
}

pub fn map_verdict(s: &str) -> Option<Verdict> {
    match s {
        "pass" | "passed" | "通过" | "成功" => Some(Verdict::Pass),
        "fail" | "failed" | "不通过" | "未通过" | "失败" => Some(Verdict::Fail),
        "uncertain" | "unknown" | "存疑" | "不确定" | "无法判断" => Some(Verdict::Uncertain),
        _ => None,
    }
}

pub fn strip_fence(text: &str) -> String {
    let mut s = text.trim().to_string();
    if let Some(pos) = s.find("```") {
        let after = &s[pos + 3..];
        let body = after.find('\n').map(|i| &after[i + 1..]).unwrap_or(after);
        s = match body.find("```") { Some(end) => body[..end].to_string(), None => body.to_string() };
        s = s.trim().to_string();
    }
    s
}

pub fn extract_json_object(text: &str) -> Option<String> {
    let s = strip_fence(text);
    let chars: Vec<char> = s.chars().collect();
    let mut start: Option<usize> = None;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for i in 0..chars.len() {
        let c = chars[i];
        if in_string {
            if escaped { escaped = false; }
            else if c == '\\' { escaped = true; }
            else if c == '"' { in_string = false; }
            continue;
        }
        if c == '"' { in_string = true; continue; }
        if c == '{' { if depth == 0 { start = Some(i); } depth += 1; }
        else if c == '}' {
            depth -= 1;
            if depth == 0 { if let Some(st) = start { return Some(chars[st..=i].iter().collect()); } }
            if depth < 0 { depth = 0; start = None; }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_json_verdict() {
        let p = parse(r#"{"verdict":"pass","reason":"界面正确","evidence":["图1"],"confidence":1.3}"#).unwrap();
        assert_eq!(p.verdict, Verdict::Pass);
        assert_eq!(p.reason, "界面正确");
        assert_eq!(p.evidence, vec!["图1"]);
        assert_eq!(p.confidence, Some(1.0));
    }

    #[test]
    fn parses_fenced_chinese_verdict() {
        let p = parse("```json\n{\"verdict\":\"不通过\",\"reason\":\"缺按钮\",\"confidence\":\"0.8\"}\n```").unwrap();
        assert_eq!(p.verdict, Verdict::Fail);
        assert_eq!(p.reason, "缺按钮");
        assert_eq!(p.confidence, Some(0.8));
    }

    #[test]
    fn repairs_unterminated_reason() {
        let p = parse(r#"{"verdict":"uncertain","reason":"画面太暗看不清"#).unwrap();
        assert_eq!(p.verdict, Verdict::Uncertain);
        assert_eq!(p.reason, "画面太暗看不清");
    }

    #[test]
    fn rejects_unknown_verdict() {
        assert!(parse(r#"{"verdict":"maybe","reason":"x"}"#).is_none());
    }
}
