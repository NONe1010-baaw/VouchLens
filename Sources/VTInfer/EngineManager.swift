import Foundation
import VTCore

public enum EngineError: LocalizedError {
    case binaryMissing(String)
    case fileMissing(String)
    case startFailed(String)
    case timeout(String)
    case exitedEarly(String)

    public var errorDescription: String? {
        switch self {
        case .binaryMissing(let p): return "找不到 llama-server 可执行文件：\(p)"
        case .fileMissing(let p): return "缺少模型文件：\(p)"
        case .startFailed(let s): return "引擎启动失败：\(s)"
        case .timeout(let s): return "引擎加载超时：\(s)"
        case .exitedEarly(let s): return "引擎进程提前退出：\(s)"
        }
    }
}

/// 管理 VouchLens 专属的 llama-server 进程（独立端口 11435，不碰其它本地模型服务）。
public final class EngineManager: @unchecked Sendable {
    public static let shared = EngineManager()

    private let lock = NSLock()
    private var proc: Process?
    private var logHandle: FileHandle?
    private var currentPort: Int?
    public private(set) var loadedPresetID: String?

    public init() {}

    public var logURL: URL { AppPaths.logsDir.appendingPathComponent("engine.log") }

    // MARK: 状态

    /// 当前服务已加载的模型 alias（nil = 未就绪/未启动）
    public func readyAlias(settings: AppSettings) async -> String? {
        let client = LlamaClient(port: settings.port)
        guard let ids = try? await client.models(timeout: 2) else { return nil }
        return ids.first
    }

    // MARK: 启动

    /// 确保指定预设的模型已在本地服务加载；若加载的是别的模型则重启切换。
    public func ensureRunning(preset: ModelPreset,
                              settings: AppSettings,
                              progress: ((String) -> Void)? = nil) async throws {
        let fm = FileManager.default
        let bin = settings.resolvedEngineBinary
        guard fm.isExecutableFile(atPath: bin) else { throw EngineError.binaryMissing(bin) }
        let modelPath = preset.modelPath(settings: settings)
        let mmprojPath = preset.mmprojPath(settings: settings)
        guard fm.fileExists(atPath: modelPath) else { throw EngineError.fileMissing(modelPath) }
        guard fm.fileExists(atPath: mmprojPath) else { throw EngineError.fileMissing(mmprojPath) }

        if let alias = await readyAlias(settings: settings), alias == preset.alias {
            lock.lock(); loadedPresetID = preset.id; lock.unlock()
            return
        }

        progress?("启动本地模型引擎（\(preset.displayName)）…")
        stop()
        terminateForeignListeners(port: settings.port)
        if !waitPortFree(port: settings.port, timeout: 4) {
            // 仍被别的东西占着（不是 llama-server 或没来得及退出）
            let holders = portListeners(port: settings.port).map(String.init).joined(separator: ",")
            throw EngineError.startFailed("端口 \(settings.port) 仍被占用（pid: \(holders.isEmpty ? "未知" : holders)）")
        }
        try launch(preset: preset, settings: settings, bin: bin, modelPath: modelPath, mmprojPath: mmprojPath)
        lock.lock(); currentPort = settings.port; lock.unlock()

        let deadline = Date().addingTimeInterval(240)
        let client = LlamaClient(port: settings.port)
        while Date() < deadline {
            try? await Task.sleep(nanoseconds: 400_000_000)
            if let ids = try? await client.models(timeout: 2), ids.contains(preset.alias) {
                lock.lock(); loadedPresetID = preset.id; lock.unlock()
                return
            }
            lock.lock()
            let alive = proc?.isRunning ?? false
            lock.unlock()
            if !alive {
                // 进程退出（可能是端口被占或参数不支持），带日志尾部报错
                throw EngineError.exitedEarly(String(tailLog(lines: 12).suffix(600)))
            }
        }
        stop()
        throw EngineError.timeout("\(preset.displayName) 240 秒内未就绪；日志：\(tailLog(lines: 12).suffix(500))")
    }

    private func launch(preset: ModelPreset, settings: AppSettings, bin: String, modelPath: String, mmprojPath: String) throws {
        let ctx = preset.contextLength > 0 ? preset.contextLength : settings.contextLength
        let p = Process()
        p.executableURL = URL(fileURLWithPath: bin)
        p.arguments = [
            "-m", modelPath,
            "--mmproj", mmprojPath,
            "-c", String(ctx),
            "-ngl", "99",
            "--host", "127.0.0.1",
            "--port", String(settings.port),
            "--alias", preset.alias,
            "--no-webui"
        ]
        let handle = logFileHandle()
        p.standardOutput = handle ?? FileHandle.nullDevice
        p.standardError = handle ?? FileHandle.nullDevice
        // llama-server 解码视频时要调用 PATH 里的 ffprobe；从访达启动的 App 只有系统最小 PATH，
        // 必须显式把 ffmpeg 所在目录和 Homebrew 常见目录补进去，否则视频直喂会报
        // "ffprobe failed for '<buffer>' (is ffprobe in PATH?)"。
        var env = ProcessInfo.processInfo.environment
        var searchDirs: [String] = []
        if let ffmpegDir = ToolLocator.directory(ofResolved: settings.resolvedFfmpegPath) { searchDirs.append(ffmpegDir) }
        searchDirs += ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
        if let current = env["PATH"], !current.isEmpty {
            searchDirs += current.split(separator: ":").map(String.init)
        }
        var seen = Set<String>()
        let merged = searchDirs.filter { !$0.isEmpty && $0 != "." && seen.insert($0).inserted }
        env["PATH"] = merged.joined(separator: ":")
        p.environment = env
        do {
            try p.run()
        } catch {
            throw EngineError.startFailed("\(error)")
        }
        lock.lock()
        proc = p
        logHandle = handle
        lock.unlock()
    }

    private func logFileHandle() -> FileHandle? {
        let url = logURL
        if !FileManager.default.fileExists(atPath: url.path) {
            FileManager.default.createFile(atPath: url.path, contents: nil)
        }
        let h = try? FileHandle(forWritingTo: url)
        _ = try? h?.seekToEnd()
        return h
    }

    private func tailLog(lines: Int) -> String {
        guard let s = try? String(contentsOf: logURL, encoding: .utf8) else { return "" }
        return s.split(separator: "\n").suffix(lines).joined(separator: "\n")
    }

    public func stop() {
        lock.lock()
        let p = proc
        proc = nil
        loadedPresetID = nil
        let h = logHandle
        logHandle = nil
        lock.unlock()
        if let p, p.isRunning {
            p.terminate()
            // 最多等 3 秒，不退则强杀
            let deadline = Date().addingTimeInterval(3)
            while p.isRunning && Date() < deadline {
                Thread.sleep(forTimeInterval: 0.05)
            }
            if p.isRunning { kill(p.processIdentifier, SIGKILL) }
            p.waitUntilExit()
        }
        try? h?.close()
        // 清理自己端口上的残留（异常退出 / 上次冒烟遗留的 llama-server）
        lock.lock()
        let port = currentPort
        currentPort = nil
        lock.unlock()
        if let port {
            terminateForeignListeners(port: port)
            _ = waitPortFree(port: port, timeout: 2)
        }
    }

    /// 端口上正在监听的 PID 列表
    private func portListeners(port: Int) -> [Int32] {
        let lsof = Process()
        lsof.executableURL = URL(fileURLWithPath: "/usr/sbin/lsof")
        lsof.arguments = ["-ti", "tcp:\(port)"]
        let pipe = Pipe()
        lsof.standardOutput = pipe
        lsof.standardError = FileHandle.nullDevice
        do {
            try lsof.run()
        } catch { return [] }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        lsof.waitUntilExit()
        let out = String(data: data, encoding: .utf8) ?? ""
        return out.split(separator: "\n").compactMap { Int32($0.trimmingCharacters(in: .whitespaces)) }
    }

    /// 等端口空闲（无人监听）
    @discardableResult
    private func waitPortFree(port: Int, timeout: TimeInterval) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if portListeners(port: port).isEmpty { return true }
            Thread.sleep(forTimeInterval: 0.15)
        }
        return portListeners(port: port).isEmpty
    }

    /// 停掉占用 VouchLens 端口的残留 llama-server（只杀命令行含 llama-server 的进程，不动别的服务）。
    private func terminateForeignListeners(port: Int) {
        for pid in portListeners(port: port) {
            let ps = Process()
            ps.executableURL = URL(fileURLWithPath: "/bin/ps")
            ps.arguments = ["-p", String(pid), "-o", "comm="]
            let p2 = Pipe()
            ps.standardOutput = p2
            ps.standardError = FileHandle.nullDevice
            guard (try? ps.run()) != nil else { continue }
            ps.waitUntilExit()
            let comm = String(data: p2.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            if comm.contains("llama-server") {
                kill(pid, SIGTERM)
            }
        }
        // 给 1.5 秒正常退出，不退则 SIGKILL（仅 llama-server）
        let deadline = Date().addingTimeInterval(1.5)
        while Date() < deadline {
            let left = portListeners(port: port)
            if left.isEmpty { return }
            Thread.sleep(forTimeInterval: 0.1)
        }
        for pid in portListeners(port: port) {
            let ps = Process()
            ps.executableURL = URL(fileURLWithPath: "/bin/ps")
            ps.arguments = ["-p", String(pid), "-o", "comm="]
            let p2 = Pipe()
            ps.standardOutput = p2
            ps.standardError = FileHandle.nullDevice
            guard (try? ps.run()) != nil else { continue }
            ps.waitUntilExit()
            let comm = String(data: p2.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            if comm.contains("llama-server") {
                kill(pid, SIGKILL)
            }
        }
    }
}
