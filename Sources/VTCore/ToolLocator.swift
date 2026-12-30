import Foundation

/// 可执行文件定位器。
///
/// 设置里的 `engineBinary` / `whisperBinary` / `ffmpegPath` 既可以写绝对路径（或 `~/...`），
/// 也可以只写命令名（`llama-server`、`ffmpeg`、`whisper-cli`）。写命令名时会依次在：
/// 继承的 `PATH`、`~/LocalEngines`、Homebrew（`/opt/homebrew/bin`、`/usr/local/bin`）、MacPorts（`/opt/local/bin`）
/// 里查找；找不到时原样返回，由调用方报「找不到工具」错误。
public enum ToolLocator {
    /// 除 `PATH` 外额外搜索的目录（按优先级）。
    public static var extraSearchDirs: [String] {
        [AppPaths.expand("~/LocalEngines"), "/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
    }

    /// 把设置里的路径解析成可直接执行/启动的真实路径。
    public static func resolve(_ configured: String, environment: [String: String] = ProcessInfo.processInfo.environment) -> String {
        let trimmed = configured.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return trimmed }
        let expanded = AppPaths.expand(trimmed)
        // 显式路径（含 /）按原样返回，不做搜索
        if expanded.contains("/") { return expanded }
        var dirs: [String] = []
        if let path = environment["PATH"], !path.isEmpty {
            dirs += path.split(separator: ":").map(String.init)
        }
        dirs += extraSearchDirs
        return searchExecutable(named: expanded, in: dirs) ?? expanded
    }

    /// 在给定目录列表里查找可执行文件。
    public static func searchExecutable(named name: String, in dirs: [String]) -> String? {
        let fm = FileManager.default
        var seen = Set<String>()
        for dir in dirs where !dir.isEmpty && dir != "." {
            guard seen.insert(dir).inserted else { continue }
            let candidate = (dir as NSString).appendingPathComponent(name)
            if fm.isExecutableFile(atPath: candidate) { return candidate }
        }
        return nil
    }

    /// 可执行文件所在目录（用于给子进程拼接 PATH）。找不到时返回 nil。
    public static func directory(ofResolved resolved: String) -> String? {
        guard resolved.contains("/") else { return nil }
        let dir = (resolved as NSString).deletingLastPathComponent
        return dir.isEmpty ? nil : dir
    }
}