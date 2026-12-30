import Foundation
import VTCore
import VTInfer

/// 汇总「环境」状态：模型是否就位、权限状态。界面环境提示条 / 设置页 / MCP 共用同一份口径。
public enum EnvironmentInspector {
    public struct FileStatus: Codable, Sendable {
        public var path: String
        public var role: String?
        public var bytes: Int64
        public var present: Bool
        public var sizeOK: Bool
        public var actualBytes: Int64
    }

    public struct ModelStatus: Codable, Sendable, Identifiable {
        public var id: String
        public var displayName: String
        public var params: String
        public var quant: String?
        public var license: String?
        public var repo: String?
        public var capabilities: [String]
        public var summary: String
        public var totalBytes: Int64
        public var missingBytes: Int64
        public var available: Bool
        public var downloadable: Bool
        public var files: [FileStatus]
    }

    public struct PermissionStatus: Codable, Sendable {
        public var microphone: String
        public var screenRecording: String
        public var accessibility: String
    }

    public static func permissions() -> PermissionStatus {
        let s = PermissionChecker.snapshot()
        return PermissionStatus(microphone: s["microphone"] ?? "not_determined",
                                screenRecording: s["screenRecording"] ?? "denied",
                                accessibility: s["accessibility"] ?? "denied")
    }

    public static func modelStatuses(settings: AppSettings) -> [ModelStatus] {
        var out: [ModelStatus] = []
        var seen = Set<String>()
        let fm = FileManager.default

        if let link = ModelLinkStore.load() {
            for m in link.models {
                seen.insert(m.id)
                let preset = ModelCatalog.preset(id: m.id)
                var files: [FileStatus] = []
                var missing: Int64 = 0
                for e in m.files {
                    let st = ModelLinkStore.fileState(e, settings: settings)
                    files.append(FileStatus(path: e.path, role: e.role, bytes: e.bytes, present: st.present, sizeOK: st.sizeOK, actualBytes: st.actualBytes))
                    if !st.sizeOK {
                        // 已下载的 .part 会续传，按剩余字节估算
                        let partPath = e.absolutePath(settings: settings) + ".part"
                        let partSize = ((try? fm.attributesOfItem(atPath: partPath)[.size]) as? NSNumber)?.int64Value ?? 0
                        missing += max(0, e.bytes - min(partSize, e.bytes))
                    }
                }
                let shortName = m.displayName.replacingOccurrences(of: "-Instruct", with: "")
                out.append(ModelStatus(id: m.id, displayName: shortName, params: m.params, quant: m.quant,
                                       license: m.license, repo: m.repo, capabilities: m.capabilities,
                                       summary: preset?.notes ?? "", totalBytes: m.totalBytes, missingBytes: missing,
                                       available: files.allSatisfy { $0.sizeOK }, downloadable: true, files: files))
            }
        }

        for p in ModelCatalog.presets where !seen.contains(p.id) {
            func stat(_ path: String) -> (present: Bool, size: Int64) {
                let attrs = try? fm.attributesOfItem(atPath: path)
                let size = (attrs?[.size] as? NSNumber)?.int64Value ?? 0
                return (fm.fileExists(atPath: path), size)
            }
            let m = stat(p.modelPath(settings: settings))
            let mm = stat(p.mmprojPath(settings: settings))
            let files = [
                FileStatus(path: p.modelFile, role: "model", bytes: m.size, present: m.present, sizeOK: m.present && m.size > 0, actualBytes: m.size),
                FileStatus(path: p.mmprojFile, role: "mmproj", bytes: mm.size, present: mm.present, sizeOK: mm.present && mm.size > 0, actualBytes: mm.size)
            ]
            var caps = ["text", "image"]
            if p.supportsAudio { caps.append("audio") }
            if p.supportsVideo { caps.append("video") }
            out.append(ModelStatus(id: p.id, displayName: p.displayName, params: p.params, quant: nil, license: nil, repo: nil,
                                   capabilities: caps, summary: p.notes, totalBytes: m.size + mm.size, missingBytes: 0,
                                   available: p.isAvailable(settings: settings), downloadable: false, files: files))
        }

        let order = ["qwen3-vl-4b": 0, "lfm3-omni-2b": 1, "qwen3.5-4b": 2]
        out.sort { ($0.id, $1.id) == ("", "") ? false : (order[$0.id] ?? 99) < (order[$1.id] ?? 99) }
        return out
    }

    /// 用于 MCP models_list：附加 download 字段（nil / 当前进度）
    public static func modelsListDict(settings: AppSettings, activeDownload: DownloadSnapshot?) -> [String: Any] {
        let statuses = modelStatuses(settings: settings)
        var models: [[String: Any]] = []
        for m in statuses {
            var d: [String: Any] = [
                "id": m.id,
                "displayName": m.displayName,
                "params": m.params,
                "capabilities": m.capabilities,
                "totalBytes": m.totalBytes,
                "available": m.available,
                "missingBytes": m.missingBytes,
                "downloadable": m.downloadable,
                "files": m.files.map { f -> [String: Any] in
                    ["path": f.path, "role": f.role ?? NSNull(), "bytes": f.bytes, "present": f.present, "sizeOK": f.sizeOK]
                }
            ]
            d["quant"] = m.quant ?? NSNull()
            d["license"] = m.license ?? NSNull()
            d["repo"] = m.repo ?? NSNull()
            if let a = activeDownload, a.modelID == m.id {
                d["download"] = [
                    "state": a.state.rawValue,
                    "downloadedBytes": a.downloadedBytes,
                    "totalBytes": a.totalBytes
                ]
            } else {
                d["download"] = NSNull()
            }
            models.append(d)
        }
        let linkURL = ModelLinkStore.sourceURL()
        return [
            "modelsRoot": AppPaths.expand(settings.modelsRoot),
            "linkFile": linkURL?.path ?? NSNull(),
            "activeDownloadModelId": activeDownload?.modelID ?? NSNull(),
            "models": models
        ]
    }
}