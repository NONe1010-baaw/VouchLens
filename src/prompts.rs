use crate::models::TestCase;

pub const SYSTEM: &str = r#"你是「VouchLens」软件测试判定助手。用户会给出测试目标、期望结果，以及证据（界面截图、录屏视频、音频或音频转写文本）。
请只针对当前检查点做判定，并按下面的 JSON 格式输出，除这个 JSON 对象外不要输出任何文字、不要用 Markdown 代码块：
{"verdict":"pass|fail|uncertain","reason":"不超过80字的中文理由","evidence":["引用的证据标识，例如 图1、帧@00:03.0、音频转写[00:01-00:04]"],"confidence":0到1之间的小数}
判定规则：
1. pass：证据清楚显示期望的行为/界面/结果成立。
2. fail：证据清楚显示与期望不符（缺元素、报错、错误文案、无响应、期望的声音/提示没出现等）。
3. uncertain：证据不足、画面模糊、无法从证据判断时选它，不要硬猜。
4. reason 必须描述你在证据里实际看到/听到的内容，必须引用至少一个 evidence 里的证据标识；不要编造没看到的内容。
5. confidence 表示你对本次判定的把握。"#;

pub const RETRY_SUFFIX: &str = "\n\n上一次输出不是合法 JSON。请严格只输出一个 JSON 对象，例如 {\"verdict\":\"pass\",\"reason\":\"图1中……\",\"evidence\":[\"图1\"],\"confidence\":0.9}";

pub fn user_text(tc: &TestCase, checkpoint: &str, idx: usize, count: usize, evidence_summary: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("【测试用例】{}", if tc.title.trim().is_empty() { "（未命名）" } else { &tc.title }));
    if !tc.instruction.trim().is_empty() { lines.push(format!("【操作步骤/说明】\n{}", tc.instruction)); }
    lines.push(format!("【期望结果】\n{}", tc.expectation));
    lines.push(format!("【当前检查点】（{}/{}）\n{}", idx + 1, count, checkpoint));
    lines.push(format!("【证据说明】\n{}", evidence_summary));
    lines.push("请判定当前检查点是否通过，只输出 JSON。".into());
    lines.join("\n\n")
}
