import Foundation
import VTCore

public enum ReportWriter {
    /// 写 markdown 报告并返回路径
    public static func write(run: TestRun, testCase: TestCase, to dir: URL) -> URL? {
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent("report.md")

        let df = DateFormatter()
        df.dateFormat = "yyyy-MM-dd HH:mm:ss"
        var md: [String] = []
        md.append("# VouchLens 测试报告：\(run.caseTitle.isEmpty ? "（未命名）" : run.caseTitle)")
        md.append("")
        md.append("- 时间：\(df.string(from: run.startedAt))")
        md.append("- 模型：\(run.modelName) (`\(run.modelID)`)")
        md.append("- 耗时：\(String(format: "%.1f", run.durationSec)) 秒")
        md.append("- **总判定：\(run.overall.displayName)**")
        md.append("")
        if !testCase.instruction.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            md.append("## 操作步骤/说明")
            md.append("")
            md.append(testCase.instruction)
            md.append("")
        }
        md.append("## 期望结果")
        md.append("")
        md.append(testCase.expectation)
        md.append("")
        md.append("## 检查点判定")
        md.append("")
        md.append("| # | 检查点 | 判定 | 置信度 | 理由 | 证据 |")
        md.append("|---|---|---|---|---|---|")
        for (i, cp) in run.checkpoints.enumerated() {
            let conf = cp.confidence.map { String(format: "%.2f", $0) } ?? "-"
            let ev = cp.evidence.joined(separator: "；").replacingOccurrences(of: "|", with: "/")
            let reason = cp.reason.replacingOccurrences(of: "|", with: "/").replacingOccurrences(of: "\n", with: " ")
            let name = cp.name.replacingOccurrences(of: "|", with: "/").replacingOccurrences(of: "\n", with: " ")
            md.append("| \(i + 1) | \(name) | \(cp.verdict.displayName) | \(conf) | \(reason) | \(ev) |")
        }
        md.append("")
        md.append("## 证据")
        md.append("")
        if run.evidence.isEmpty {
            md.append("（无附件证据，仅文字判定）")
        } else {
            for ev in run.evidence {
                switch ev.kind {
                case "image", "frame":
                    if let p = ev.path {
                        md.append("- \(ev.label)：![\(ev.label)](\(p))  \n  文件：`\(p)`")
                    } else {
                        md.append("- \(ev.label)")
                    }
                case "transcript":
                    md.append("- \(ev.label)：")
                    md.append("")
                    md.append("```")
                    md.append(ev.detail ?? "")
                    md.append("```")
                default:
                    md.append("- \(ev.label)\(ev.detail.map { "：" + $0 } ?? "")")
                }
            }
        }
        md.append("")
        md.append("---")
        md.append("由 VouchLens 本机多模态模型自动判定，仅作辅助参考；全部素材与推理均在本地完成。")
        md.append("")
        do {
            try md.joined(separator: "\n").write(to: url, atomically: true, encoding: .utf8)
            return url
        } catch {
            return nil
        }
    }
}