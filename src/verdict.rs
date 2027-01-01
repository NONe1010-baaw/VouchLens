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
    // 容错：小模型偶尔会把模板原样抄成 "pass|fail|uncertain" 之类的管道串，取第一个可用单词。
    let verdict = map_verdict(&raw_verdict)
        .or_else(|| raw_verdict.split('|').map(|s| s.trim()).find_map(map_verdict))?;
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

const TITLE_EDGE_JUNK: &str = " \t\r\n\"'“”‘’「」『』《》【】()（）[]{}<>《》〈〉。.,，、!！?？:：;；-—–~·*#`";

/// 清洗模型给出的自动标题：去掉代码块/引号/「标题：」之类的前缀和标点，只留一行，限制长度。
pub fn clean_title(raw: &str) -> String {
    let fenced = strip_fence(raw);
    let mut t = fenced.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("").to_string();
    // 包成 JSON 的（{"title": "..."}）取 title 字段；解析不了就放弃
    if t.starts_with('{') {
        match serde_json::from_str::<Value>(&t).ok().and_then(|v| v.get("title").and_then(|x| x.as_str()).map(|s| s.trim().to_string())) {
            Some(title) if !title.is_empty() => t = title,
            _ => return String::new(),
        }
    }
    loop {
        let before = t.clone();
        for prefix in ["测试标题：", "测试标题:", "标题：", "标题:", "标题", "title:", "title：", "Title:", "TITLE:"] {
            if let Some(rest) = t.strip_prefix(prefix) {
                let r = rest.trim_start_matches(|c: char| c == ' ' || c == ':' || c == '：' || c == '「' || c == '“' || c == '"');
                if !r.is_empty() { t = r.to_string(); }
            }
        }
        t = t.trim_matches(|c: char| TITLE_EDGE_JUNK.contains(c)).to_string();
        if t == before { break; }
    }
    // 去掉反引号等残留，合并内部空白
    t = t.replace('`', "").replace('\n', " ");
    t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.contains("\"title\"") || t.starts_with('{') { return String::new(); }
    let chars: Vec<char> = t.chars().collect();
    if chars.len() > 24 { t = chars[..24].iter().collect::<String>(); }
    t.trim().to_string()
}

/// 自动标题是否可用：长度合理，且不混入通过/不通过/存疑/pass/fail 之类的结论词。
pub fn title_looks_valid(t: &str) -> bool {
    let n = t.chars().count();
    if !(2..=24).contains(&n) { return false; }
    let lower = t.to_lowercase();
    if ["pass", "fail", "uncertain", "通过", "存疑"].iter().any(|k| lower.contains(k)) { return false; }
    // 标题必须包含至少一个中文或字母
    !t.chars().all(|c| !(c.is_alphabetic() || c == ' '))
}

/// 标题兜底：模型给出的标题不可用时，从检查点/期望结果截一个短标题。
pub fn fallback_title(tc: &crate::models::TestCase) -> String {
    let base = tc.checkpoints.as_ref()
        .and_then(|v| v.iter().map(|s| s.trim()).find(|s| !s.is_empty()))
        .map(|s| s.to_string())
        .unwrap_or_else(|| tc.expectation.clone());
    let line = base.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
    let line = line.trim_start_matches(|c: char| c.is_ascii_digit() || ".、)）．:：-•·* ".contains(c));
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() { return "界面监视判定".into(); }
    let mut t: String = chars.iter().take(20).collect();
    if chars.len() > 20 { t.push('…'); }
    t.trim().to_string()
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

    #[test]
    fn accepts_pipe_template_echo_taking_first_token() {
        let p = parse(r#"{"verdict":"pass|pass|uncertain","reason":"画面显示正常","evidence":["帧1@00:00.0"],"confidence":0.9}"#).unwrap();
        assert_eq!(p.verdict, Verdict::Pass);
        let p = parse(r#"{"verdict":"失败|pass","reason":"报错了"}"#).unwrap();
        assert_eq!(p.verdict, Verdict::Fail);
        assert!(parse(r#"{"verdict":"maybe|unknown2","reason":"x"}"#).is_none());
    }

    #[test]
    fn cleans_model_titles() {
        assert_eq!(clean_title("标题：「登录页错误提示检查」。\n"), "登录页错误提示检查");
        assert_eq!(clean_title("```\n全屏边栏导航项检查\n```"), "全屏边栏导航项检查");
        assert_eq!(clean_title("  “搜索框显示检查”  "), "搜索框显示检查");
        assert_eq!(clean_title("{\"title\":\"登录页提示检查\"}"), "登录页提示检查");
        assert_eq!(clean_title("{\"foo\":1}"), "");
        assert!(clean_title(&"很长".repeat(30)).chars().count() <= 24);
        assert!(title_looks_valid("登录页错误提示检查"));
        assert!(!title_looks_valid("判定通过"));
        assert!(!title_looks_valid("fail"));
        assert!(!title_looks_valid(""));
        assert!(!title_looks_valid("a"));
    }

    #[test]
    fn fallback_title_uses_first_checkpoint_or_expectation() {
        let mut tc = crate::models::TestCase::new("", "", "1. 左侧边栏包含三个导航项\n2. 没有报错", Vec::new());
        assert_eq!(fallback_title(&tc), "左侧边栏包含三个导航项");
        tc.expectation = "页面正常显示".into();
        assert_eq!(fallback_title(&tc), "页面正常显示");
        tc.expectation = String::new();
        assert_eq!(fallback_title(&tc), "界面监视判定");
    }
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
