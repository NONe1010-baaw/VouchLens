import Foundation

// MARK: - 附件

public enum AttachmentKind: String, Codable, CaseIterable, Sendable {
    case image
    case audio
    case video

    public var displayName: String {
        switch self {
        case .image: return "图片"
        case .audio: return "音频"
        case .video: return "视频"
        }
    }
}

public struct Attachment: Codable, Identifiable, Hashable, Sendable {
    public var id: String
    public var path: String
    public var kind: AttachmentKind
    public var note: String

    public init(id: String = UUID().uuidString, path: String, kind: AttachmentKind, note: String = "") {
        self.id = id
        self.path = path
        self.kind = kind
        self.note = note
    }

    public var fileName: String { (path as NSString).lastPathComponent }
}

// MARK: - 测试用例

public struct TestCase: Codable, Identifiable, Sendable {
    public var id: String
    public var title: String
    /// 测试步骤 / 操作说明（文字）
    public var instruction: String
    /// 期望结果（判定依据）
    public var expectation: String
    public var attachments: [Attachment]
    /// 可选：调用方显式给出的检查点（MCP 调用方常用）；为空时由 CheckpointBuilder 从期望结果拆
    public var checkpoints: [String]?
    public var createdAt: Date
    public var updatedAt: Date

    public init(id: String = UUID().uuidString,
                title: String = "",
                instruction: String = "",
                expectation: String = "",
                attachments: [Attachment] = [],
                checkpoints: [String]? = nil,
                createdAt: Date = Date(),
                updatedAt: Date = Date()) {
        self.id = id
        self.title = title
        self.instruction = instruction
        self.expectation = expectation
        self.attachments = attachments
        self.checkpoints = checkpoints
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

// MARK: - 判定

public enum Verdict: String, Codable, CaseIterable, Sendable {
    case pass
    case fail
    case uncertain

    public var displayName: String {
        switch self {
        case .pass: return "通过"
        case .fail: return "不通过"
        case .uncertain: return "存疑"
        }
    }
}

public struct CheckpointVerdict: Codable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var verdict: Verdict
    public var reason: String
    public var evidence: [String]
    public var confidence: Double?
    public var attempts: Int
    public var raw: String?

    public init(id: String = UUID().uuidString,
                name: String,
                verdict: Verdict,
                reason: String,
                evidence: [String] = [],
                confidence: Double? = nil,
                attempts: Int = 1,
                raw: String? = nil) {
        self.id = id
        self.name = name
        self.verdict = verdict
        self.reason = reason
        self.evidence = evidence
        self.confidence = confidence
        self.attempts = attempts
        self.raw = raw
    }
}

/// 证据条目：时间轴/附件在本次运行中的预处理结果
public struct EvidenceItem: Codable, Identifiable, Sendable {
    public var id: String
    public var kind: String        // image / frame / audio / transcript / video
    public var label: String       // 例如 "帧 @00:03.0" / "附件 1"
    public var timeSec: Double?
    public var path: String?
    public var detail: String?

    public init(id: String = UUID().uuidString,
                kind: String,
                label: String,
                timeSec: Double? = nil,
                path: String? = nil,
                detail: String? = nil) {
        self.id = id
        self.kind = kind
        self.label = label
        self.timeSec = timeSec
        self.path = path
        self.detail = detail
    }
}

public struct TestRun: Codable, Identifiable, Sendable {
    public var id: String
    public var caseID: String
    public var caseTitle: String
    public var modelID: String
    public var modelName: String
    public var startedAt: Date
    public var durationSec: Double
    public var overall: Verdict
    public var checkpoints: [CheckpointVerdict]
    public var evidence: [EvidenceItem]
    public var reportPath: String?
    /// 触发来源："ui"（界面）/ "mcp"（AI 通过 MCP 调用）。nil 视为 ui。
    public var source: String?
    /// 触发方标识，例如 "claude-desktop/1.4"（取自 MCP _meta.clientInfo）
    public var client: String?

    public init(id: String = UUID().uuidString,
                caseID: String,
                caseTitle: String,
                modelID: String,
                modelName: String,
                startedAt: Date = Date(),
                durationSec: Double = 0,
                overall: Verdict = .uncertain,
                checkpoints: [CheckpointVerdict] = [],
                evidence: [EvidenceItem] = [],
                reportPath: String? = nil,
                source: String? = nil,
                client: String? = nil) {
        self.id = id
        self.caseID = caseID
        self.caseTitle = caseTitle
        self.modelID = modelID
        self.modelName = modelName
        self.startedAt = startedAt
        self.durationSec = durationSec
        self.overall = overall
        self.checkpoints = checkpoints
        self.evidence = evidence
        self.reportPath = reportPath
        self.source = source
        self.client = client
    }

    public var isFromMCP: Bool { source == "mcp" }
}

// MARK: - 汇总规则

public enum VerdictAggregator {
    /// 任一检查点不通过 → 不通过；全部通过 → 通过；其余 → 存疑
    public static func overall(_ verdicts: [Verdict]) -> Verdict {
        guard !verdicts.isEmpty else { return .uncertain }
        if verdicts.contains(.fail) { return .fail }
        if verdicts.allSatisfy({ $0 == .pass }) { return .pass }
        return .uncertain
    }
}