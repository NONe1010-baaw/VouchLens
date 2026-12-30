import Foundation

public enum AppPaths {
    /// Legacy directory names from before the rename; migrated once on first launch.
    private static let legacyAppName = "Test" + "Lens"

    static func migrateLegacyDirectory(named name: String, under parent: URL) -> URL {
        let fm = FileManager.default
        let current = parent.appendingPathComponent(name, isDirectory: true)
        let legacy = parent.appendingPathComponent(legacyAppName, isDirectory: true)
        if !fm.fileExists(atPath: current.path), fm.fileExists(atPath: legacy.path) {
            try? fm.moveItem(at: legacy, to: current)
        }
        try? fm.createDirectory(at: current, withIntermediateDirectories: true)
        return current
    }

    public static var supportDir: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return migrateLegacyDirectory(named: "VouchLens", under: base)
    }

    public static var dbURL: URL { supportDir.appendingPathComponent("db.sqlite") }

    /// 本地控制 API / MCP 的端口与令牌（0600，App 启动写、退出删）
    public static var controlFileURL: URL { supportDir.appendingPathComponent("control.json") }

    public static var attachmentsDir: URL {
        let d = supportDir.appendingPathComponent("attachments", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }

    public static var runsDir: URL {
        let d = supportDir.appendingPathComponent("runs", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }

    public static var logsDir: URL {
        let logs = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Logs", isDirectory: true)
        return migrateLegacyDirectory(named: "VouchLens", under: logs)
    }

    public static var tempDir: URL {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("VouchLens", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }

    /// 把 ~ 展开成绝对路径
    public static func expand(_ path: String) -> String {
        (path as NSString).expandingTildeInPath
    }
}