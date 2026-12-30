import Foundation
import VTCore

/// 音频预处理：统一转成 16kHz 单声道 WAV（供 whisper-cli 与 omni 模型直听）。
public enum AudioPrep {
    public static func wav16kMono(from path: String, ffmpeg: String) throws -> URL {
        let expanded = AppPaths.expand(path)
        guard FileManager.default.fileExists(atPath: expanded) else { throw MediaError.unreadable(path) }
        let out = AppPaths.tempDir.appendingPathComponent("audio-\(UUID().uuidString.prefix(8)).wav")
        try runFFmpeg(ffmpeg: ffmpeg, input: expanded, output: out.path)
        return out
    }

    public static func duration(of path: String, ffmpeg: String) -> Double {
        let expanded = AppPaths.expand(path)
        let ffprobe = (ffmpeg as NSString).deletingLastPathComponent + "/ffprobe"
        let p = Process()
        p.executableURL = URL(fileURLWithPath: ffprobe)
        p.arguments = ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", expanded]
        let pipe = Pipe()
        p.standardOutput = pipe
        p.standardError = FileHandle.nullDevice
        do {
            try p.run()
            p.waitUntilExit()
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            let s = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return Double(s) ?? 0
        } catch {
            return 0
        }
    }

    private static func runFFmpeg(ffmpeg: String, input: String, output: String) throws {
        let exe = AppPaths.expand(ffmpeg)
        guard FileManager.default.isExecutableFile(atPath: exe) else {
            throw MediaError.toolMissing(exe)
        }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: exe)
        p.arguments = ["-y", "-v", "error", "-i", input, "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", output]
        let errPipe = Pipe()
        p.standardOutput = FileHandle.nullDevice
        p.standardError = errPipe
        try p.run()
        p.waitUntilExit()
        if p.terminationStatus != 0 {
            let msg = String(data: errPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            throw MediaError.toolFailed("ffmpeg", p.terminationStatus, msg)
        }
        guard FileManager.default.fileExists(atPath: output) else {
            throw MediaError.toolFailed("ffmpeg", -1, "输出文件未生成")
        }
    }
}