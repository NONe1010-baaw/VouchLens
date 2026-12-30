import Foundation
import VTCore

public struct ParsedVerdict: Sendable, Equatable {
    public let verdict: Verdict
    public let reason: String
    public let evidence: [String]
    public let confidence: Double?

    public init(verdict: Verdict, reason: String, evidence: [String], confidence: Double?) {
        self.verdict = verdict
        self.reason = reason
        self.evidence = evidence
        self.confidence = confidence
    }
}

public enum VerdictParser {
    /// 解析模型输出；不是合法判定则返回 nil（调用方重试或标「存疑」）。
    public static func parse(_ text: String) -> ParsedVerdict? {
        let stripped = stripFence(text)
        // 未闭合字符串会让花括号扫描永远停在字符串内，所以先修复整段文本再试一次
        guard let jsonText = extractJSONObject(stripped) ?? extractJSONObject(repairUnterminatedString(stripped)) else { return nil }
        guard let obj = decodeObject(jsonText) ?? decodeObject(repairUnterminatedString(jsonText)) else {
            return nil
        }
        let rawVerdict = (obj["verdict"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard let verdict = mapVerdict(rawVerdict) else { return nil }
        let reason = (obj["reason"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        var evidence: [String] = []
        if let arr = obj["evidence"] as? [Any] {
            evidence = arr.compactMap { ($0 as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
        } else if let s = obj["evidence"] as? String, !s.isEmpty {
            evidence = [s]
        }
        var confidence: Double?
        if let c = obj["confidence"] as? Double {
            confidence = min(1, max(0, c))
        } else if let c = obj["confidence"] as? String, let d = Double(c) {
            confidence = min(1, max(0, d))
        }
        return ParsedVerdict(verdict: verdict,
                             reason: reason.isEmpty ? "（模型未给出理由）" : reason,
                             evidence: evidence,
                             confidence: confidence)
    }

    /// 小模型偶尔会漏掉字符串的闭合引号（如 `{"verdict":"pass","reason":"…confidence:0.99}`）。
    /// 若扫描结束时仍处于字符串内，就在末尾 `}` 前补一个引号。
    public static func repairUnterminatedString(_ json: String) -> String {
        var inString = false
        var escaped = false
        for ch in json {
            if inString {
                if escaped { escaped = false }
                else if ch == "\\" { escaped = true }
                else if ch == "\"" { inString = false }
            } else if ch == "\"" {
                inString = true
            }
        }
        guard inString else { return json }
        let trimmed = json.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasSuffix("}") {
            return String(trimmed.dropLast()) + "\"}"
        }
        return trimmed + "\""
    }

    private static func decodeObject(_ json: String) -> [String: Any]? {
        guard let data = json.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) as? [String: Any] else {
            return nil
        }
        return object
    }

    public static func mapVerdict(_ s: String) -> Verdict? {
        switch s {
        case "pass", "passed", "通过", "成功": return .pass
        case "fail", "failed", "不通过", "未通过", "失败": return .fail
        case "uncertain", "unknown", "存疑", "不确定", "无法判断": return .uncertain
        default: return nil
        }
    }

    /// 从任意文本里找出第一个可解析的 JSON 对象（处理代码块围栏、前后废话）。
    /// 去掉 ```json ... ``` 围栏与首尾空白。
    static func stripFence(_ text: String) -> String {
        var s = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if let fenceStart = s.range(of: "```") {
            let after = s[fenceStart.upperBound...]
            let firstLineEnd = after.firstIndex(of: "\n") ?? after.startIndex
            let body = after[firstLineEnd...]
            if let fenceEnd = body.range(of: "```") {
                s = String(body[..<fenceEnd.lowerBound])
            } else {
                s = String(body)
            }
            s = s.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return s
    }

    public static func extractJSONObject(_ text: String) -> String? {
        let s = stripFence(text)
        // 扫描平衡的花括号（跳过字符串内的括号）
        let chars = Array(s)
        var start: Int?
        var depth = 0
        var inString = false
        var escaped = false
        for i in 0..<chars.count {
            let c = chars[i]
            if inString {
                if escaped { escaped = false }
                else if c == "\\" { escaped = true }
                else if c == "\"" { inString = false }
                continue
            }
            if c == "\"" {
                inString = true
                continue
            }
            if c == "{" {
                if depth == 0 { start = i }
                depth += 1
            } else if c == "}" {
                depth -= 1
                if depth == 0, let st = start {
                    return String(chars[st...i])
                }
                if depth < 0 { depth = 0; start = nil }
            }
        }
        return nil
    }
}