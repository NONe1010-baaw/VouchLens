import Foundation
import VTCore

/// 本机模型预设（全部 ≤4B 参数，GGUF + mmproj，由 llama-server 加载）。
public struct ModelPreset: Codable, Identifiable, Hashable, Sendable {
    public let id: String
    public let displayName: String
    /// 相对 modelsRoot 的模型文件路径
    public let modelFile: String
    /// 相对 modelsRoot 的 mmproj 文件路径
    public let mmprojFile: String
    /// llama-server --alias
    public let alias: String
    public let contextLength: Int
    public let supportsAudio: Bool
    public let supportsVideo: Bool
    /// 视频直喂（把 mp4 原样交给 llama-server 的 mtmd 视频解码）的时长上限；0 表示不直喂，改用抽帧。
    /// Qwen-VL 系列直喂 10 秒录屏时 image token 成百上千，16GB 机器上 Metal 显存会 OOM
    /// （日志：kIOGPUCommandBufferCallbackErrorOutOfMemory → failed to decode mtmd chunk → 500）。
    public let nativeVideoMaxSeconds: Double
    /// 视频走抽帧路线时最多送给模型的帧数（每帧≈1024~2116 image tokens）
    public let maxVideoFrames: Int
    public let params: String
    public let notes: String

    public func modelPath(settings: AppSettings) -> String {
        AppPaths.expand(settings.modelsRoot) + "/" + modelFile
    }

    public func mmprojPath(settings: AppSettings) -> String {
        AppPaths.expand(settings.modelsRoot) + "/" + mmprojFile
    }

    public func isAvailable(settings: AppSettings) -> Bool {
        let fm = FileManager.default
        return fm.fileExists(atPath: modelPath(settings: settings))
            && fm.fileExists(atPath: mmprojPath(settings: settings))
    }

    /// 会输出思考过程的模型（Qwen3.5）需要按请求关闭思考
    public var requiresThinkingOff: Bool { id == "qwen3.5-4b" }

}

public enum ModelCatalog {
    public static let presets: [ModelPreset] = [
        ModelPreset(
            id: "qwen3-vl-4b",
            displayName: "Qwen3-VL-4B",
            modelFile: "qwen3-vl-4b-instruct/Qwen3VL-4B-Instruct-Q4_K_M.gguf",
            mmprojFile: "qwen3-vl-4b-instruct/mmproj-Qwen3VL-4B-Instruct-F16.gguf",
            alias: "qwen3-vl-4b",
            contextLength: 16384,
            supportsAudio: false,
            supportsVideo: true,
            nativeVideoMaxSeconds: 0,
            maxVideoFrames: 6,
            params: "4B",
            notes: "视觉主力：截图、界面文字判定最强；视频走抽帧，音频经本机转写后输入"
        ),
        ModelPreset(
            id: "lfm3-omni-2b",
            displayName: "LFM3-Omni-2B",
            modelFile: "lfm3-omni-2b/LFM3-Omni-2B-Q4_K_M.gguf",
            mmprojFile: "lfm3-omni-2b/mmproj-LFM3-Omni-2B-Q8_0.gguf",
            alias: "lfm3-omni-2b",
            contextLength: 32768,
            supportsAudio: true,
            supportsVideo: true,
            nativeVideoMaxSeconds: 20,
            maxVideoFrames: 8,
            params: "2.2B",
            notes: "全模态：直接听录音、看带声音的录屏"
        ),
        ModelPreset(
            id: "qwen3.5-4b",
            displayName: "Qwen3.5-4B",
            modelFile: "qwen3.5-4b-abliterated/Huihui-Qwen3.5-4B-abliterated.Q4_K_M.gguf",
            mmprojFile: "qwen3.5-4b-abliterated/Huihui-Qwen3.5-4B-abliterated.mmproj-Q8_0.gguf",
            alias: "qwen3.5-4b",
            contextLength: 16384,
            supportsAudio: false,
            supportsVideo: true,
            nativeVideoMaxSeconds: 0,
            maxVideoFrames: 6,
            params: "4B",
            notes: "本地已有，推理快，备用；视频走抽帧"
        )
    ]

    public static func preset(id: String) -> ModelPreset? {
        presets.first { $0.id == id }
    }

    /// 排序：可用在前，其余保持目录顺序
    public static func available(settings: AppSettings) -> [ModelPreset] {
        presets.filter { $0.isAvailable(settings: settings) }
    }
}