import Foundation
import CryptoKit
import VTCore

/// 模型下载状态快照（可跨模块观察）
public struct DownloadSnapshot: Equatable, Sendable, Codable {
    public enum State: String, Codable, Sendable {
        case downloading, verifying, ready, failed
    }
    public var modelID: String
    public var state: State
    public var fileIndex: Int
    public var fileCount: Int
    public var currentFile: String
    /// 当前文件已下载字节
    public var fileDownloadedBytes: Int64
    /// 当前文件总字节（来自 model_link.json）
    public var fileTotalBytes: Int64
    /// 整个模型已下载字节（已完成文件 + 当前文件）
    public var downloadedBytes: Int64
    public var totalBytes: Int64
    public var speedBps: Double
    public var error: String?

    public var fraction: Double {
        guard totalBytes > 0 else { return 0 }
        return min(1, max(0, Double(downloadedBytes) / Double(totalBytes)))
    }
}

/// 从 model_link.json 读取链接并下载模型：
/// 按 urls 顺序尝试 → 写 `<file>.part`（curl -C - 断点续传）→ 校验字节数 + SHA-256 → 改名为正式文件。
/// 同一时刻只允许一个下载任务。
public final class ModelDownloadManager: ObservableObject, @unchecked Sendable {
    public static let shared = ModelDownloadManager()

    @Published public private(set) var active: DownloadSnapshot?

    private let workQueue = DispatchQueue(label: "com.vouchlens.model-download", qos: .utility)
    private let stateLock = NSLock()
    private var proc: Process?
    private var cancelled = false
    private var running = false

    public init() {}

    /// 开始下载一个模型（从 model_link.json 取链接）。已在下载同一模型则返回当前状态。
    @discardableResult
    public func start(modelID: String, settings: AppSettings) -> Result<DownloadSnapshot, DownloadError> {
        stateLock.lock()
        if running, let a = active, a.modelID == modelID {
            stateLock.unlock()
            return .success(a)
        }
        if running, let a = active {
            stateLock.unlock()
            return .failure(.busy(activeModelID: a.modelID))
        }
        stateLock.unlock()

        guard let link = ModelLinkStore.load(),
              let model = link.models.first(where: { $0.id == modelID }) else {
            return .failure(.notDownloadable(modelID))
        }
        if ModelLinkStore.isModelReady(model, settings: settings) {
            let snap = DownloadSnapshot(modelID: modelID, state: .ready, fileIndex: model.files.count - 1,
                                        fileCount: model.files.count, currentFile: model.files.last?.path ?? "",
                                        fileDownloadedBytes: 0, fileTotalBytes: 0,
                                        downloadedBytes: model.totalBytes, totalBytes: model.totalBytes,
                                        speedBps: 0, error: nil)
            publish(snap)
            return .success(snap)
        }

        stateLock.lock()
        running = true
        cancelled = false
        stateLock.unlock()

        workQueue.async { [weak self] in
            self?.run(model: model, modelID: modelID, settings: settings)
        }
        // 首发快照
        let initial = DownloadSnapshot(modelID: modelID, state: .downloading, fileIndex: 0,
                                       fileCount: model.files.count, currentFile: model.files.first?.path ?? "",
                                       fileDownloadedBytes: 0, fileTotalBytes: model.files.first?.bytes ?? 0,
                                       downloadedBytes: 0, totalBytes: model.totalBytes,
                                       speedBps: 0, error: nil)
        if active?.modelID != modelID { publish(initial) }
        return .success(initial)
    }

    public func cancel() {
        stateLock.lock()
        cancelled = true
        let p = proc
        stateLock.unlock()
        p?.terminate()
    }

    public enum DownloadError: LocalizedError {
        case busy(activeModelID: String)
        case notDownloadable(String)

        public var errorDescription: String? {
            switch self {
            case .busy(let id): return "正在下载另一个模型（\(id)），请等它完成"
            case .notDownloadable(let id): return "模型 \(id) 不在 model_link.json 里，无法自动下载"
            }
        }
    }

    // MARK: - 下载主流程（后台队列）

    private func publish(_ snap: DownloadSnapshot?) {
        DispatchQueue.main.async { [weak self] in
            self?.active = snap
        }
    }

    private func isCancelled() -> Bool {
        stateLock.lock(); defer { stateLock.unlock() }
        return cancelled
    }

    private func run(model: ModelLinkModel, modelID: String, settings: AppSettings) {
        let fm = FileManager.default
        var completedBytes: Int64 = 0
        var lastError = "未知错误"

        defer {
            stateLock.lock()
            running = false
            proc = nil
            stateLock.unlock()
        }

        for (fileIdx, entry) in model.files.enumerated() {
            let destPath = entry.absolutePath(settings: settings)
            let destURL = URL(fileURLWithPath: destPath)
            let partURL = URL(fileURLWithPath: destPath + ".part")

            // 已就绪的文件跳过
            let st = ModelLinkStore.fileState(entry, settings: settings)
            if st.sizeOK {
                completedBytes += entry.bytes
                continue
            }
            // 目标存在但大小不对：删掉重下
            if st.present && !st.sizeOK {
                try? fm.removeItem(at: destURL)
            }
            try? fm.createDirectory(at: destURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            // .part 比预期大：删掉
            if let pSize = try? fm.attributesOfItem(atPath: partURL.path)[.size] as? NSNumber,
               pSize.int64Value > entry.bytes {
                try? fm.removeItem(at: partURL)
            }

            var fileDone = false
            for urlString in entry.urls {
                if isCancelled() { break }
                guard URL(string: urlString) != nil else { continue }
                if let localFile = existingFileURL(urlString) {
                    // 本地路径源（测试用）：直接复制
                    fileDone = copyLocal(localFile, to: partURL, entry: entry, modelID: modelID, fileIdx: fileIdx, fileCount: model.files.count, completedBytes: completedBytes, totalBytes: model.totalBytes)
                    if fileDone { break }
                    continue
                }
                // 下载到 .part
                let ok = downloadOne(modelID: modelID, url: urlString, entry: entry, partURL: partURL, fileIdx: fileIdx, fileCount: model.files.count,
                                      completedBytes: completedBytes, totalBytes: model.totalBytes)
                if isCancelled() { lastError = "已取消"; break }
                guard ok else {
                    lastError = "下载失败：\(URL(string: urlString)?.host ?? urlString)"
                    continue
                }
                // 校验字节数
                let partSize = ((try? fm.attributesOfItem(atPath: partURL.path)[.size]) as? NSNumber)?.int64Value ?? 0
                if partSize != entry.bytes {
                    lastError = "文件大小不符（\(partSize) ≠ \(entry.bytes)）：\(URL(string: urlString)?.host ?? urlString)"
                    continue
                }
                // 校验 SHA-256
                publish(DownloadSnapshot(modelID: modelID, state: .verifying, fileIndex: fileIdx, fileCount: model.files.count,
                                         currentFile: entry.path, fileDownloadedBytes: entry.bytes, fileTotalBytes: entry.bytes,
                                         downloadedBytes: completedBytes + entry.bytes, totalBytes: model.totalBytes, speedBps: 0, error: nil))
                if let sha = entry.sha256, !sha.isEmpty {
                    let actual = Self.sha256(of: partURL)
                    if actual != sha.lowercased() {
                        lastError = "SHA-256 校验失败：\(URL(string: urlString)?.host ?? urlString)"
                        try? fm.removeItem(at: partURL)
                        continue
                    }
                }
                fileDone = true
                break
            }

            if isCancelled() {
                publish(DownloadSnapshot(modelID: modelID, state: .failed, fileIndex: fileIdx, fileCount: model.files.count,
                                         currentFile: entry.path, fileDownloadedBytes: 0, fileTotalBytes: entry.bytes,
                                         downloadedBytes: completedBytes, totalBytes: model.totalBytes, speedBps: 0, error: "已取消"))
                return
            }
            guard fileDone else {
                publish(DownloadSnapshot(modelID: modelID, state: .failed, fileIndex: fileIdx, fileCount: model.files.count,
                                         currentFile: entry.path, fileDownloadedBytes: 0, fileTotalBytes: entry.bytes,
                                         downloadedBytes: completedBytes, totalBytes: model.totalBytes, speedBps: 0, error: lastError))
                return
            }
            // 就位
            do {
                if fm.fileExists(atPath: destPath) { try fm.removeItem(at: destURL) }
                try fm.moveItem(at: partURL, to: destURL)
            } catch {
                lastError = "保存文件失败：\(error.localizedDescription)"
                publish(DownloadSnapshot(modelID: modelID, state: .failed, fileIndex: fileIdx, fileCount: model.files.count,
                                         currentFile: entry.path, fileDownloadedBytes: 0, fileTotalBytes: entry.bytes,
                                         downloadedBytes: completedBytes, totalBytes: model.totalBytes, speedBps: 0, error: lastError))
                return
            }
            completedBytes += entry.bytes
        }

        let ready = ModelLinkStore.isModelReady(model, settings: settings)
        publish(DownloadSnapshot(modelID: modelID, state: ready ? .ready : .failed, fileIndex: model.files.count - 1, fileCount: model.files.count,
                                 currentFile: "", fileDownloadedBytes: 0, fileTotalBytes: 0,
                                 downloadedBytes: ready ? model.totalBytes : completedBytes, totalBytes: model.totalBytes, speedBps: 0,
                                 error: ready ? nil : lastError))
        // 3 秒后清掉“ready”快照，避免界面长期残留
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
            if self?.active?.modelID == modelID, self?.active?.state == .ready {
                self?.active = nil
            }
        }
    }

    /// 仅用于测试：把 "file://" 或已有的本地绝对路径当下载源
    private func existingFileURL(_ urlString: String) -> URL? {
        if urlString.hasPrefix("file://") { return URL(string: urlString) }
        return nil
    }

    private func copyLocal(_ src: URL, to partURL: URL, entry: ModelLinkFileEntry, modelID: String, fileIdx: Int, fileCount: Int,
                           completedBytes: Int64, totalBytes: Int64) -> Bool {
        do {
            let fm = FileManager.default
            if fm.fileExists(atPath: partURL.path) { try fm.removeItem(at: partURL) }
            try fm.copyItem(at: src, to: partURL)
            publish(DownloadSnapshot(modelID: modelID, state: .downloading, fileIndex: fileIdx, fileCount: fileCount,
                                     currentFile: entry.path, fileDownloadedBytes: entry.bytes, fileTotalBytes: entry.bytes,
                                     downloadedBytes: completedBytes + entry.bytes, totalBytes: totalBytes, speedBps: 0, error: nil))
            return true
        } catch {
            return false
        }
    }

    /// 用系统 curl 下载单个文件到 .part；轮询 .part 大小报告进度。返回 curl 是否成功退出。
    private func downloadOne(modelID: String, url: String, entry: ModelLinkFileEntry, partURL: URL, fileIdx: Int, fileCount: Int,
                             completedBytes: Int64, totalBytes: Int64) -> Bool {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/curl")
        p.arguments = [
            "-L", "--fail", "--silent", "--show-error",
            "-C", "-",
            "--connect-timeout", "20",
            "--retry", "3", "--retry-delay", "2",
            "-o", partURL.path,
            url
        ]
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        stateLock.lock()
        proc = p
        stateLock.unlock()
        do {
            try p.run()
        } catch {
            return false
        }

        // 轮询进度（直到进程退出）
        var lastBytes: Int64 = ((try? FileManager.default.attributesOfItem(atPath: partURL.path)[.size]) as? NSNumber)?.int64Value ?? 0
        var lastTime = Date()
        var lastPublished = Date.distantPast
        while p.isRunning {
            Thread.sleep(forTimeInterval: 0.4)
            let now = Date()
            let cur = ((try? FileManager.default.attributesOfItem(atPath: partURL.path)[.size]) as? NSNumber)?.int64Value ?? 0
            let dt = now.timeIntervalSince(lastTime)
            var speed = 0.0
            if dt > 0.3 {
                speed = Double(max(0, cur - lastBytes)) / dt
                lastBytes = cur
                lastTime = now
            }
            if now.timeIntervalSince(lastPublished) >= 0.5 || !p.isRunning {
                lastPublished = now
                publish(DownloadSnapshot(modelID: modelID, state: .downloading, fileIndex: fileIdx, fileCount: fileCount,
                                         currentFile: entry.path, fileDownloadedBytes: cur, fileTotalBytes: entry.bytes,
                                         downloadedBytes: min(totalBytes, completedBytes + cur), totalBytes: totalBytes, speedBps: speed, error: nil))
            }
        }
        p.waitUntilExit()
        stateLock.lock()
        proc = nil
        stateLock.unlock()
        return p.terminationStatus == 0
    }

    // MARK: - SHA-256

    public static func sha256(of url: URL) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        var hasher = SHA256()
        while true {
            let chunk = try? handle.read(upToCount: 4 * 1024 * 1024)
            guard let chunk, !chunk.isEmpty else { break }
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }
}
