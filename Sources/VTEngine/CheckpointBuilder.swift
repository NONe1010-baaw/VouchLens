import Foundation
import VTCore

/// 把用例拆成检查点：期望/步骤里的编号行或项目符号行逐条成点；没有分条则整体一个检查点。
public enum CheckpointBuilder {
    public static let maxCheckpoints = 6

    public static func checkpoints(for tc: TestCase) -> [String] {
        // 调用方显式给出的检查点优先（MCP 调用方常用）
        if let explicit = tc.checkpoints {
            let cleaned = explicit.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
            if !cleaned.isEmpty { return Array(cleaned.prefix(maxCheckpoints)) }
        }
        let expLines = parseListLines(tc.expectation)
        let instLines = parseListLines(tc.instruction)
        var points: [String] = []

        if expLines.count >= 1 {
            points.append(contentsOf: expLines)
        } else if !tc.expectation.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            points.append("期望结果是否成立：" + tc.expectation.trimmingCharacters(in: .whitespacesAndNewlines))
        }

        if points.isEmpty && !instLines.isEmpty {
            points = instLines.map { "步骤是否完成且结果符合预期：\($0)" }
        }
        if points.isEmpty {
            points = ["整体是否满足用例期望"]
        }
        if points.count > maxCheckpoints {
            points = Array(points.prefix(maxCheckpoints))
        }
        return points
    }

    /// 解析形如 "1. xxx"、"1、xxx"、"1) xxx"、"- xxx"、"• xxx"、"* xxx"、"步骤1：xxx" 的行；否则返回空数组
    public static func parseListLines(_ text: String) -> [String] {
        let lines = text.components(separatedBy: .newlines)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
        var out: [String] = []
        let patterns = [
            #"^\d+\s*[\.、\)．）]\s*(.+)$"#,
            #"^[-•\*·]\s+(.+)$"#,
            #"^第?\s*\d+\s*步[:：\.]?\s*(.+)$"#
        ]
        var matched = 0
        for line in lines {
            for p in patterns {
                if let re = try? NSRegularExpression(pattern: p),
                   let m = re.firstMatch(in: line, range: NSRange(line.startIndex..., in: line)),
                   let r = Range(m.range(at: 1), in: line) {
                    let s = String(line[r]).trimmingCharacters(in: .whitespaces)
                    if !s.isEmpty { out.append(s); matched += 1 }
                    break
                }
            }
        }
        // 只有一半以上行是列表行才认为这是分条格式
        if matched >= 1 && matched * 2 >= lines.count {
            return out
        }
        return []
    }
}