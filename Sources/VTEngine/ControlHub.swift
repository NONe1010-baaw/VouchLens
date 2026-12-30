import Foundation
import VTCore
import VTInfer

/// M2 控制面中枢：持有协调器、下载器与控制服务，负责本机 MCP 控制服务的启停与状态。
/// 启停与状态读写线程安全（内部锁保护）；不依赖 AppKit / SwiftUI。
public final class ControlHub: @unchecked Sendable {
    public static let shared = ControlHub()

    public let coordinator: RunCoordinator = .shared
    public let downloads: ModelDownloadManager = .shared
    public let service = AppControlService()
    public let startTime = Date()

    private let stateLock = NSLock()
    private var _serverRunning = false
    private var _lastError: String?
    private var _enabled = false
    private var _started = false

    /// 控制服务是否在运行（线程安全读取，UI 随时可读）
    public private(set) var serverRunning: Bool {
        get {
            stateLock.lock()
            defer { stateLock.unlock() }
            return _serverRunning
        }
        set {
            stateLock.lock()
            _serverRunning = newValue
            stateLock.unlock()
        }
    }

    /// 最近一次启动失败原因（nil = 无错误；线程安全读取）
    public private(set) var lastError: String? {
        get {
            stateLock.lock()
            defer { stateLock.unlock() }
            return _lastError
        }
        set {
            stateLock.lock()
            _lastError = newValue
            stateLock.unlock()
        }
    }

    public var httpPort: Int { VouchLensInfo.controlPort }

    /// 打包在 .app/Contents/MacOS/vouchlens-mcp 的 stdio 桥路径
    public var stdioBinaryPath: String {
        Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/vouchlens-mcp").path
    }

    /// 给 MCP 客户端复制的配置 JSON：{"mcpServers":{"vouchlens":{"command":"<stdioBinaryPath>"}}}
    public func mcpConfigJSON() -> String {
        let obj: [String: Any] = ["mcpServers": ["vouchlens": ["command": stdioBinaryPath]]]
        let data = (try? JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys])) ?? Data()
        return String(data: data, encoding: .utf8) ?? "{}"
    }

    /// 按设置启动（幂等）：读 AppSettings.load().mcpEnabled → 开启则启动 ControlServer 并路由到 service.route。
    public func start() {
        let settings = AppSettings.load()
        let enabled = settings.mcpEnabled

        stateLock.lock()
        _enabled = enabled
        let alreadyRunning = _started && _serverRunning
        stateLock.unlock()

        guard enabled else {
            if ControlServer.shared.isRunning {
                ControlServer.shared.stop()
            }
            stateLock.lock()
            _started = false
            _serverRunning = false
            _lastError = nil
            stateLock.unlock()
            return
        }
        if alreadyRunning && ControlServer.shared.isRunning { return }
        launchServer()
    }

    /// 立即启停（不负责保存设置）：false → 停止并删 control.json；true → 未运行则启动。
    public func applyMCPEnabled(_ enabled: Bool) {
        stateLock.lock()
        _enabled = enabled
        stateLock.unlock()

        if enabled {
            if ControlServer.shared.isRunning && serverRunning {
                lastError = nil
                return
            }
            if ControlServer.shared.isRunning {
                // 服务器已由别处启动：确保状态与之一致
                lastError = nil
                serverRunning = true
                stateLock.lock()
                _started = true
                stateLock.unlock()
                return
            }
            launchServer()
        } else {
            ControlServer.shared.stop()
            stateLock.lock()
            _started = false
            _serverRunning = false
            _lastError = nil
            stateLock.unlock()
        }
    }

    /// 退出收尾：取消下载、停引擎、停控制服务（删除 control.json）
    public func shutdown() {
        downloads.cancel()
        EngineManager.shared.stop()
        ControlServer.shared.stop()
        stateLock.lock()
        _started = false
        _serverRunning = false
        stateLock.unlock()
    }

    // MARK: - 内部

    private func launchServer() {
        do {
            let svc = service
            try ControlServer.shared.start(port: httpPort) { req in
                svc.route(req)
            }
            stateLock.lock()
            _started = true
            _serverRunning = true
            _lastError = nil
            stateLock.unlock()
        } catch {
            stateLock.lock()
            _started = false
            _serverRunning = false
            _lastError = "MCP 服务启动失败：\(error.localizedDescription)"
            stateLock.unlock()
        }
    }
}