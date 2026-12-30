use crate::models::TestCase;
pub const MAX_CHECKPOINTS: usize = 12;

pub fn checkpoints_for(tc: &TestCase) -> Vec<String> {
    if let Some(explicit) = &tc.checkpoints {
        let cleaned: Vec<String> = explicit.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        if !cleaned.is_empty() { return cleaned.into_iter().take(MAX_CHECKPOINTS).collect(); }
    }
    let exp_lines = parse_list_lines(&tc.expectation);
    let inst_lines = parse_list_lines(&tc.instruction);
    let mut points: Vec<String> = Vec::new();
    if !exp_lines.is_empty() {
        points.extend(exp_lines);
    } else if !tc.expectation.trim().is_empty() {
        points.push(format!("期望结果是否成立：{}", tc.expectation.trim()));
    }
    if points.is_empty() && !inst_lines.is_empty() {
        points = inst_lines.into_iter().map(|s| format!("步骤是否完成且结果符合预期：{}", s)).collect();
    }
    if points.is_empty() { points.push("整体是否满足用例期望".into()); }
    points.truncate(MAX_CHECKPOINTS);
    points
}

pub fn parse_list_lines(text: &str) -> Vec<String> {
    let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let mut out = Vec::new();
    let mut matched = 0usize;
    for line in &lines {
        if let Some(s) = parse_one(line) {
            if !s.is_empty() { out.push(s); matched += 1; }
        }
    }
    if matched >= 1 && matched * 2 >= lines.len() { out } else { Vec::new() }
}

fn parse_one(line: &str) -> Option<String> {
    // 1. xxx / 1、xxx / 1) xxx / 1．xxx / 1）xxx
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() && chars[i].is_ascii_digit() { i += 1; }
    if i > 0 {
        let mut j = i;
        while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t') { j += 1; }
        if j < chars.len() && matches!(chars[j], '.' | '、' | ')' | '．' | '）') {
            let s: String = chars[j + 1..].iter().collect();
            return Some(s.trim().to_string());
        }
    }
    // 步骤1：xxx / 第1步：xxx / 第 1 步 xxx
    let mut rest = line;
    if let Some(r) = rest.strip_prefix("第") { rest = r; } else if let Some(r) = rest.strip_prefix("步骤") { rest = r; } else { rest = ""; }
    let rest_trimmed = rest.trim_start();
    if !rest_trimmed.is_empty() {
        let cs: Vec<char> = rest_trimmed.chars().collect();
        let mut k = 0;
        while k < cs.len() && (cs[k].is_ascii_digit() || cs[k] == ' ') { k += 1; }
        if k > 0 && cs[0].is_ascii_digit() {
            let mut r2: String = cs[k..].iter().collect();
            if let Some(x) = r2.strip_prefix("步") { r2 = x.to_string(); }
            let r2 = r2.trim_start_matches(|c| c == ':' || c == '：' || c == '.' || c == ' ' || c == '\t');
            if !r2.trim().is_empty() { return Some(r2.trim().to_string()); }
        }
    }
    // - xxx / • xxx / * xxx / · xxx
    for prefix in ["- ", "• ", "* ", "· "] {
        if let Some(s) = line.strip_prefix(prefix) { return Some(s.trim().to_string()); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::TestCase;

    fn case(expect: &str, instruction: &str) -> TestCase {
        TestCase::new("t", instruction, expect, vec![])
    }

    #[test]
    fn splits_numbered_expectations() {
        let pts = checkpoints_for(&case("1. 按钮可见\n2. 点击后弹窗打开", ""));
        assert_eq!(pts, vec!["按钮可见", "点击后弹窗打开"]);
    }

    #[test]
    fn supports_chinese_step_markers() {
        let pts = parse_list_lines("步骤1：打开首页\n第2步：点击登录\n步骤 3 输入密码");
        assert_eq!(pts, vec!["打开首页", "点击登录", "输入密码"]);
    }

    #[test]
    fn falls_back_to_single_expectation_and_caps() {
        let pts = checkpoints_for(&case("界面正常显示", ""));
        assert_eq!(pts, vec!["期望结果是否成立：界面正常显示"]);
        let many = (1..=20).map(|i| format!("{}. 点{i}", i)).collect::<Vec<_>>().join("\n");
        assert_eq!(checkpoints_for(&case(&many, "")).len(), MAX_CHECKPOINTS);
    }
}
