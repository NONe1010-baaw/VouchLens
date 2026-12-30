import Foundation
import VTCore

public enum Prompts {
    public static let system = """
    你是「VouchLens」软件测试判定助手。用户会给出测试目标、期望结果，以及证据（界面截图、录屏视频、音频或音频转写文本）。
    请只针对当前检查点做判定，并按下面的 JSON 格式输出，除这个 JSON 对象外不要输出任何文字、不要用 Markdown 代码块：
    {"verdict":"pass|fail|uncertain","reason":"不超过80字的中文理由","evidence":["引用的证据标识，例如 图1、帧@00:03.0、音频转写[00:01-00:04]"],"confidence":0到1之间的小数}
    判定规则：
    1. pass：证据清楚显示期望的行为/界面/结果成立。
    2. fail：证据清楚显示与期望不符（缺元素、报错、错误文案、无响应、期望的声音/提示没出现等）。
    3. uncertain：证据不足、画面模糊、无法从证据判断时选它，不要硬猜。
    4. reason 必须描述你在证据里实际看到/听到的内容，必须引用至少一个 evidence 里的证据标识；不要编造没看到的内容。
    5. confidence 表示你对本次判定的把握。
    """

    public static func userText(testCase: TestCase,
                                checkpoint: String,
                                checkpointIndex: Int,
                                checkpointCount: Int,
                                evidenceSummary: String) -> String {
        var lines: [String] = []
        lines.append("【测试用例】\(testCase.title.isEmpty ? "（未命名）" : testCase.title)")
        if !testCase.instruction.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lines.append("【操作步骤/说明】\n\(testCase.instruction)")
        }
        lines.append("【期望结果】\n\(testCase.expectation)")
        lines.append("【当前检查点】（\(checkpointIndex + 1)/\(checkpointCount)）\n\(checkpoint)")
        lines.append("【证据说明】\n\(evidenceSummary)")
        lines.append("请判定当前检查点是否通过，只输出 JSON。")
        return lines.joined(separator: "\n\n")
    }

    public static let retrySuffix = "\n\n上一次输出不是合法 JSON。请严格只输出一个 JSON 对象，例如 {\"verdict\":\"pass\",\"reason\":\"图1中……\",\"evidence\":[\"图1\"],\"confidence\":0.9}"
}