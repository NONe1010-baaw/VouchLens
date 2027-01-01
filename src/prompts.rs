use crate::models::TestCase;

pub const SYSTEM: &str = r#"你是「VouchLens」软件测试判定助手。用户会给出测试目标、期望结果，以及证据（界面截图、按时间先后排列的屏幕监视画面、录屏视频、音频或音频转写文本；监视流程里还会有监视模型整理的观察记录，它只是辅助）。
请只针对当前检查点做判定，并且只输出一个 JSON 对象；不要用 Markdown 代码块，不要输出 JSON 以外的任何文字。
JSON 格式：{"verdict":"……","reason":"……","evidence":["……"],"confidence":0.5}
字段要求：
- verdict：只能填 pass、fail、uncertain 这三个英文单词中的一个，不要填其它内容。
- reason：不超过 80 字的中文，说明你在证据里实际看到/听到的内容，并引用证据标识（如 图1、帧1@00:03.0、音频转写[00:01-00:04]、监视观察记录）。
- evidence：字符串数组，填你引用的证据标识。
- confidence：0 到 1 之间的数字，表示你对本次判定的把握。
判定规则：
1. pass：证据清楚显示期望的行为/界面/结果成立。
2. fail：证据清楚显示与期望不符（缺元素、报错、错误文案、无响应、期望的声音/提示没出现等）。
3. uncertain：证据不足、画面模糊、无法从证据判断时选它，不要硬猜。
4. reason 必须描述你在证据里实际看到/听到的内容，必须引用至少一个 evidence 里的证据标识；不要编造没看到的内容。若监视观察记录与画面不一致，以画面为准。"#;

/// 监视阶段：全模态小模型（LFM3-Omni-2B）观看连续画面并客观记录可见信息。
pub const OBSERVE_SYSTEM: &str = r#"你是「VouchLens」的屏幕监视助手。你负责观看屏幕或指定程序连续截取的画面，并客观记录画面中可见的信息，供后续判定使用。不要判定测试是否通过，只陈述画面里实际看到的事实，不要猜测。用简洁的中文回答。"#;

/// 自动标题：让模型根据监视目标和期望结果概括一个短标题。
pub const TITLE_SYSTEM: &str = r#"请根据下面给出的监视目标和期望结果，给这次软件界面检查起一个中文标题。标题要概括检查的对象和内容，长度 6 到 16 个字，例如“登录页错误提示检查”。不要标点，不要引号，不要“标题：”之类的前缀，不要解释，只输出标题本身。"#;

pub const RETRY_SUFFIX: &str = "\n\n上一次输出不是合法 JSON。请严格只输出一个 JSON 对象，例如 {\"verdict\":\"pass\",\"reason\":\"图1中……\",\"evidence\":[\"图1\"],\"confidence\":0.9}";

pub fn user_text(tc: &TestCase, checkpoint: &str, idx: usize, count: usize, evidence_summary: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    if !tc.title.trim().is_empty() {
        lines.push(format!("【测试用例】{}", tc.title.trim()));
    }
    if let Some(t) = tc.target.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        lines.push(format!("【监视目标】{}", t));
    }
    if !tc.instruction.trim().is_empty() {
        lines.push(format!("【操作步骤/说明】\n{}", tc.instruction));
    }
    lines.push(format!("【期望结果】\n{}", tc.expectation));
    lines.push(format!("【当前检查点】（{}/{}）\n{}", idx + 1, count, checkpoint));
    lines.push(format!("【证据说明】\n{}", evidence_summary));
    lines.push("请判定当前检查点是否通过，只输出 JSON。".into());
    lines.join("\n\n")
}

/// 监视阶段的提示词：让全模态小模型观看连续画面，产出观察记录。
pub fn observe_user_text(target_label: &str, tc: &TestCase, frame_lines: &[String]) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("【监视目标】{}", target_label));
    lines.push(format!("【观察重点（测试期望）】\n{}", tc.expectation));
    if !tc.instruction.trim().is_empty() {
        lines.push(format!("【操作步骤/补充说明】\n{}", tc.instruction));
    }
    lines.push(format!("【监视画面】下面按时间顺序给出 {} 帧屏幕画面，每帧的编号与时间如下：\n{}",
                       frame_lines.len(), frame_lines.join("\n")));
    lines.push("请客观记录你在画面里看到的信息，供后续判定使用。要求：\n1. 只写画面里实际可见的内容，不要猜测，不要判断测试是否通过。\n2. 用中文分点写：\n   - 画面概况：当前显示的程序、窗口或页面；\n   - 逐帧内容：每帧的关键界面元素、按钮、标题和可见文字（特别是与观察重点相关的，文字尽量照原文记准）；\n   - 画面变化：帧与帧之间发生了什么变化；\n   - 与观察重点相关的事实：期望里提到的界面元素、文字或状态出现在哪些帧（引用上面的帧编号，如 帧3@00:10.0），没有出现的也说明。\n3. 总计不超过 400 字。".into());
    lines.join("\n\n")
}

/// 自动标题用的输入：监视目标 + 期望结果。
pub fn title_user_text(tc: &TestCase) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(t) = tc.target.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        lines.push(format!("【监视目标】{}", t));
    }
    lines.push(format!("【期望结果】\n{}", tc.expectation));
    lines.join("\n")
}
