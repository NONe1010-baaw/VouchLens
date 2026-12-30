import Foundation

/// 全局设置。存 UserDefaults(JSON)，UI 与 CLI 共用。
/// 自定义解码：老版本存储缺字段时回落到默认值，新增设置项不丢旧配置。
public struct AppSettings: Codable, Equatable, Sendable {
    /// 可写绝对路径或命令名；命令名按 PATH、~/LocalEngines、Homebrew 目录查找
    public var engineBinary: String = "llama-server"
    public var port: Int = 11435
    public var modelsRoot: String = "~/models"
    public var contextLength: Int = 32768
    public var defaultModelID: String = "qwen3-vl-4b"
    public var maxImageEdge: Int = 1400
    public var videoFPS: Double = 1.0
    public var maxFrames: Int = 8
    public var whisperBinary: String = "whisper-cli"
    public var whisperModel: String = "~/models/asr/whisper/ggml-large-v3-turbo.bin"
    public var ffmpegPath: String = "ffmpeg"
    public var temperature: Double = 0
    /// 本地 MCP 服务开关（仅 127.0.0.1）
    public var mcpEnabled: Bool = true

    public init() {}

    /// 解析后的真实可执行路径（引擎 / whisper / ffmpeg）
    public var resolvedEngineBinary: String { ToolLocator.resolve(engineBinary) }
    public var resolvedWhisperBinary: String { ToolLocator.resolve(whisperBinary) }
    public var resolvedFfmpegPath: String { ToolLocator.resolve(ffmpegPath) }

    enum CodingKeys: String, CodingKey {
        case engineBinary, port, modelsRoot, contextLength, defaultModelID
        case maxImageEdge, videoFPS, maxFrames, whisperBinary, whisperModel
        case ffmpegPath, temperature, mcpEnabled
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = AppSettings()
        engineBinary = try c.decodeIfPresent(String.self, forKey: .engineBinary) ?? d.engineBinary
        port = try c.decodeIfPresent(Int.self, forKey: .port) ?? d.port
        modelsRoot = try c.decodeIfPresent(String.self, forKey: .modelsRoot) ?? d.modelsRoot
        contextLength = try c.decodeIfPresent(Int.self, forKey: .contextLength) ?? d.contextLength
        defaultModelID = try c.decodeIfPresent(String.self, forKey: .defaultModelID) ?? d.defaultModelID
        maxImageEdge = try c.decodeIfPresent(Int.self, forKey: .maxImageEdge) ?? d.maxImageEdge
        videoFPS = try c.decodeIfPresent(Double.self, forKey: .videoFPS) ?? d.videoFPS
        maxFrames = try c.decodeIfPresent(Int.self, forKey: .maxFrames) ?? d.maxFrames
        whisperBinary = try c.decodeIfPresent(String.self, forKey: .whisperBinary) ?? d.whisperBinary
        whisperModel = try c.decodeIfPresent(String.self, forKey: .whisperModel) ?? d.whisperModel
        ffmpegPath = try c.decodeIfPresent(String.self, forKey: .ffmpegPath) ?? d.ffmpegPath
        temperature = try c.decodeIfPresent(Double.self, forKey: .temperature) ?? d.temperature
        mcpEnabled = try c.decodeIfPresent(Bool.self, forKey: .mcpEnabled) ?? d.mcpEnabled
    }

    private static let key = "VouchLens.settings.v1"
    /// Settings key used before the rename; read once if the new key is absent.
    private static let legacyKey = "Test" + "Lens.settings.v1"

    public static func load() -> AppSettings {
        if let data = UserDefaults.standard.data(forKey: key),
           let s = try? JSONDecoder().decode(AppSettings.self, from: data) {
            return s
        }
        if let data = UserDefaults.standard.data(forKey: legacyKey),
           let s = try? JSONDecoder().decode(AppSettings.self, from: data) {
            s.save()
            return s
        }
        return AppSettings()
    }

    public func save() {
        if let data = try? JSONEncoder().encode(self) {
            UserDefaults.standard.set(data, forKey: Self.key)
        }
    }
}