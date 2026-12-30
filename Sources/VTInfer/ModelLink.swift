import Foundation
import VTCore

/// Resources/model_link.json 的结构：模型下载清单（链接、字节数、SHA-256）。
public struct ModelLinkFile: Codable, Sendable {
    public var schema: Int
    public var updated: String?
    public var note: String?
    public var models: [ModelLinkModel]

    public static func decode(_ data: Data) throws -> ModelLinkFile {
        try JSONDecoder().decode(ModelLinkFile.self, from: data)
    }
}

public struct ModelLinkModel: Codable, Sendable, Identifiable {
    public var id: String
    public var displayName: String
    public var params: String
    public var quant: String?
    public var license: String?
    public var repo: String?
    public var capabilities: [String]
    public var totalBytes: Int64
    public var files: [ModelLinkFileEntry]
}

public struct ModelLinkFileEntry: Codable, Sendable {
    /// 相对 modelsRoot 的路径
    public var path: String
    public var role: String?
    public var bytes: Int64
    public var sha256: String?
    public var urls: [String]

    public func absolutePath(settings: AppSettings) -> String {
        AppPaths.expand(settings.modelsRoot) + "/" + path
    }

    public var hostNames: [String] {
        urls.compactMap { URL(string: $0)?.host }
    }
}

/// 读取并缓存 model_link.json。查找顺序：Bundle 资源 → 可执行文件旁的 ../Resources → 当前目录及上级的 Resources。
public enum ModelLinkStore {
    private static let cacheLock = NSLock()
    private static var cached: ModelLinkFile?
    private static var cachedSource: URL?

    public static func locate(in bundle: Bundle = .main) -> URL? {
        let fm = FileManager.default
        var candidates: [URL] = []
        if let env = ProcessInfo.processInfo.environment["VOUCHLENS_MODEL_LINK"], !env.isEmpty {
            candidates.append(URL(fileURLWithPath: env))
        }
        if let u = bundle.url(forResource: "model_link", withExtension: "json") { candidates.append(u) }
        if let exe = bundle.executableURL ?? bundle.executablePath.map({ URL(fileURLWithPath: $0) }) {
            candidates.append(exe.deletingLastPathComponent().deletingLastPathComponent()
                .appendingPathComponent("Resources/model_link.json"))
            // 可执行文件在 Contents/MacOS/ → ../Resources 上面已覆盖；CLI 在 .build/release → ../../Resources 兜底
            candidates.append(exe.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
                .appendingPathComponent("Resources/model_link.json"))
        }
        let cwd = URL(fileURLWithPath: fm.currentDirectoryPath)
        candidates.append(cwd.appendingPathComponent("Resources/model_link.json"))
        candidates.append(cwd.deletingLastPathComponent().appendingPathComponent("Resources/model_link.json"))
        return candidates.first { fm.fileExists(atPath: $0.path) }
    }

    public static func load() -> ModelLinkFile? {
        cacheLock.lock(); defer { cacheLock.unlock() }
        if let cached { return cached }
        guard let url = locate(), let data = try? Data(contentsOf: url) else { return nil }
        guard let file = try? ModelLinkFile.decode(data) else { return nil }
        cached = file
        cachedSource = url
        return file
    }

    public static func reload() {
        cacheLock.lock()
        cached = nil
        cachedSource = nil
        cacheLock.unlock()
        _ = load()
    }

    public static func sourceURL() -> URL? {
        if cachedSource != nil { _ = load() }
        cacheLock.lock(); defer { cacheLock.unlock() }
        return cachedSource
    }

    /// 单个文件当前状态（存在？字节数对吗？）
    public static func fileState(_ entry: ModelLinkFileEntry, settings: AppSettings) -> (present: Bool, sizeOK: Bool, actualBytes: Int64) {
        let path = entry.absolutePath(settings: settings)
        let attrs = try? FileManager.default.attributesOfItem(atPath: path)
        let size = (attrs?[.size] as? NSNumber)?.int64Value ?? 0
        let present = FileManager.default.fileExists(atPath: path)
        return (present, present && size == entry.bytes, size)
    }

    /// 模型是否完整可用
    public static func isModelReady(_ model: ModelLinkModel, settings: AppSettings) -> Bool {
        model.files.allSatisfy { fileState($0, settings: settings).sizeOK }
    }
}