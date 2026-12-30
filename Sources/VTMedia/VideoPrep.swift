import Foundation
import AVFoundation
import CoreGraphics
import VTCore

/// 视频预处理：按时间均匀抽帧（用于不支持视频直喂的模型，也用于证据回溯）。
public enum VideoPrep {
    public struct Frame: Sendable {
        public let timeSec: Double
        public let path: String
    }

    public struct Info: Sendable {
        public let durationSec: Double
        public let width: Int
        public let height: Int
    }

    public static func info(video path: String, ffmpeg: String) throws -> Info {
        let asset = AVURLAsset(url: URL(fileURLWithPath: AppPaths.expand(path)))
        let dur = CMTimeGetSeconds(asset.duration)
        let track = asset.tracks(withMediaType: .video).first
        let size = track?.naturalSize ?? .zero
        return Info(durationSec: dur.isFinite ? dur : 0,
                    width: Int(abs(size.width)),
                    height: Int(abs(size.height)))
    }

    /// 非 mp4 的视频用 ffmpeg 转成 mp4（给模型直喂用）；mp4 原样返回。
    public static func ensureMP4(video path: String, ffmpeg: String) throws -> String {
        let expanded = AppPaths.expand(path)
        if expanded.lowercased().hasSuffix(".mp4") { return expanded }
        let out = AppPaths.tempDir.appendingPathComponent("video-\(UUID().uuidString.prefix(8)).mp4").path
        let exe = AppPaths.expand(ffmpeg)
        guard FileManager.default.isExecutableFile(atPath: exe) else { throw MediaError.toolMissing(exe) }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: exe)
        p.arguments = ["-y", "-v", "error", "-i", expanded, "-c:v", "libx264", "-preset", "veryfast", "-crf", "26", "-c:a", "aac", "-movflags", "+faststart", out]
        let errPipe = Pipe()
        p.standardOutput = FileHandle.nullDevice
        p.standardError = errPipe
        try p.run()
        p.waitUntilExit()
        guard p.terminationStatus == 0, FileManager.default.fileExists(atPath: out) else {
            let msg = String(data: errPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            throw MediaError.toolFailed("ffmpeg", p.terminationStatus, String(msg.prefix(300)))
        }
        return out
    }

    /// 均匀抽帧到 outDir，返回按时间排序的帧列表。最多 maxFrames 帧、长边 1280。
    public static func extractFrames(video path: String,
                                     maxFrames: Int,
                                     maxEdge: Int = 1280,
                                     outDir: URL) async throws -> [Frame] {
        let asset = AVURLAsset(url: URL(fileURLWithPath: AppPaths.expand(path)))
        let duration = CMTimeGetSeconds(asset.duration)
        guard duration.isFinite, duration > 0 else { throw MediaError.empty("视频时长无效：\(path)") }

        let n = max(1, min(maxFrames, Int(ceil(duration)))) // 至少每 1 秒 1 帧上限
        try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)

        let gen = AVAssetImageGenerator(asset: asset)
        gen.appliesPreferredTrackTransform = true
        gen.maximumSize = CGSize(width: maxEdge, height: maxEdge)
        gen.requestedTimeToleranceBefore = CMTime(seconds: 0.2, preferredTimescale: 600)
        gen.requestedTimeToleranceAfter = CMTime(seconds: 0.2, preferredTimescale: 600)

        var frames: [Frame] = []
        for i in 0..<n {
            let t = duration * (Double(i) + 0.5) / Double(n)
            let time = CMTime(seconds: t, preferredTimescale: 600)
            do {
                let (image, actual) = try await gen.image(at: time)
                let data = try ImagePrep.encodeJPEG(image, quality: 0.85)
                let u = outDir.appendingPathComponent(String(format: "frame_%02d.jpg", i))
                try data.write(to: u)
                frames.append(Frame(timeSec: CMTimeGetSeconds(actual), path: u.path))
            } catch {
                // 单帧失败不致命，跳过
            }
        }
        return frames
    }
}