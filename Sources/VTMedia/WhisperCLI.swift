import Foundation
import VTCore

/// 本地语音识别兜底：调用 whisper-cli 转写带时间码的分段文本。
public final class WhisperCLI {
    public struct Segment: Codable, Sendable {
        public let start: Double
        public let end: Double
        public let text: String
    }

    private let binary: String
    private let model: String

    public init(settings: AppSettings = .load()) {
        self.binary = settings.resolvedWhisperBinary
        self.model = AppPaths.expand(settings.whisperModel)
    }

    public var isAvailable: Bool {
        FileManager.default.isExecutableFile(atPath: binary) && FileManager.default.fileExists(atPath: model)
    }

    public func transcribe(wav: URL, language: String = "auto") throws -> [Segment] {
        guard isAvailable else { throw MediaError.toolMissing("whisper-cli / 模型文件") }
        let prefix = AppPaths.tempDir.appendingPathComponent("asr-\(UUID().uuidString.prefix(8))")
        let jsonURL = prefix.appendingPathExtension("json")
        try? FileManager.default.removeItem(at: jsonURL)

        let p = Process()
        p.executableURL = URL(fileURLWithPath: binary)
        p.arguments = ["-m", model, "-f", wav.path, "-l", language, "-oj", "-of", prefix.path, "-np"]
        let errPipe = Pipe()
        p.standardOutput = FileHandle.nullDevice
        p.standardError = errPipe
        try p.run()
        p.waitUntilExit()
        guard p.terminationStatus == 0, let data = try? Data(contentsOf: jsonURL) else {
            let msg = String(data: errPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            throw MediaError.toolFailed("whisper-cli", p.terminationStatus, String(msg.prefix(300)))
        }

        guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              let arr = obj["transcription"] as? [[String: Any]] else {
            return []
        }
        var out: [Segment] = []
        for item in arr {
            let text = (item["text"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if text.isEmpty { continue }
            let offs = item["offsets"] as? [String: Any]
            let fromMs = (offs?["from"] as? Double) ?? Double(offs?["from"] as? Int ?? 0)
            let toMs = (offs?["to"] as? Double) ?? Double(offs?["to"] as? Int ?? 0)
            out.append(Segment(start: fromMs / 1000.0, end: toMs / 1000.0, text: text))
        }
        return out
    }

    /// 格式化成带时间码的文本
    public static func format(_ segments: [Segment]) -> String {
        segments.map { seg in
            String(format: "[%02d:%04.1f-%02d:%04.1f] %@",
                   Int(seg.start) / 60, seg.start.truncatingRemainder(dividingBy: 60),
                   Int(seg.end) / 60, seg.end.truncatingRemainder(dividingBy: 60),
                   seg.text)
        }.joined(separator: "\n")
    }
}