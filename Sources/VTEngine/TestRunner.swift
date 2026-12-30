import Foundation
import VTCore
import VTMedia
import VTInfer

public enum RunnerError: LocalizedError {
    case noModel
    case modelUnavailable(ModelPreset)

    public var errorDescription: String? {
        switch self {
        case .noModel: return "没有可用的模型预设"
        case .modelUnavailable(let p):
            return "模型「\(p.displayName)」的文件还没下载完整（需要 \(p.modelFile) 与 \(p.mmprojFile)）"
        }
    }
}

/// 测试执行器：证据预处理 → 启动/复用本机引擎 → 逐检查点判定 → 汇总落库 + 报告。
public final class TestRunner {
    public typealias ProgressHandler = @Sendable (String) -> Void

    private let settings: AppSettings
    private let engine: EngineManager
    private let store: Store

    public init(settings: AppSettings = .load(),
                engine: EngineManager = .shared,
                store: Store = .shared) {
        self.settings = settings
        self.engine = engine
        self.store = store
    }

    public func run(testCase: TestCase,
                    modelID: String,
                    runID: String? = nil,
                    source: String = "ui",
                    client: String? = nil,
                    progress: ProgressHandler? = nil) async throws -> TestRun {
        let started = Date()
        guard let preset = ModelCatalog.preset(id: modelID) ?? ModelCatalog.available(settings: settings).first else {
            throw RunnerError.noModel
        }
        guard preset.isAvailable(settings: settings) else {
            throw RunnerError.modelUnavailable(preset)
        }
        try Task.checkCancellation()

        let runID = runID ?? UUID().uuidString
        let runDir = AppPaths.runsDir.appendingPathComponent(runID, isDirectory: true)
        let evidenceDir = runDir.appendingPathComponent("evidence", isDirectory: true)
        try? FileManager.default.createDirectory(at: evidenceDir, withIntermediateDirectories: true)

        // 1. 证据预处理
        progress?("整理证据（图片 / 音频 / 视频）…")
        let media = try await prepareMedia(testCase: testCase, preset: preset, evidenceDir: evidenceDir, progress: progress)
        try Task.checkCancellation()

        // 2. 启动/复用模型引擎
        try await engine.ensureRunning(preset: preset, settings: settings, progress: progress)
        try Task.checkCancellation()

        // 3. 逐检查点判定
        let points = CheckpointBuilder.checkpoints(for: testCase)
        let llama = LlamaClient(port: settings.port)
        let templateKwargs: [String: Any]? = preset.requiresThinkingOff ? ["enable_thinking": false] : nil
        var cps: [CheckpointVerdict] = []
        // 引擎级 5xx（Metal 显存不足 / mtmd chunk 失败等）会让 llama-server 的后端停在错误状态，
        // 之后的请求都会跟着失败；这里给整次判定留一次「重启引擎再试」的机会。
        var engineRestartsLeft = 1

        for (idx, point) in points.enumerated() {
            try Task.checkCancellation()
            progress?("模型判定中（\(idx + 1)/\(points.count)）：\(String(point.prefix(24)))")
            let userText = Prompts.userText(testCase: testCase,
                                            checkpoint: point,
                                            checkpointIndex: idx,
                                            checkpointCount: points.count,
                                            evidenceSummary: media.summary)
            var contentParts: [[String: Any]] = [LlamaClient.textPart(userText)]
            contentParts.append(contentsOf: media.parts)
            let baseMessages: [[String: Any]] = [
                ["role": "system", "content": Prompts.system],
                ["role": "user", "content": contentParts]
            ]

            var attempts = 0
            var parsed: ParsedVerdict?
            var lastRaw = ""
            var messages = baseMessages
            while attempts < 2 {
                try Task.checkCancellation()
                attempts += 1
                let raw: String
                do {
                    raw = try await llama.chat(messages: messages,
                                               maxTokens: 420,
                                               temperature: settings.temperature,
                                               templateKwargs: templateKwargs)
                } catch let err as LlamaError {
                    if case .http(let code, _) = err, code >= 500, engineRestartsLeft > 0 {
                        engineRestartsLeft -= 1
                        progress?("模型引擎异常（HTTP \(code)），正在重启引擎后重试…")
                        engine.stop()
                        try await Task.sleep(nanoseconds: 800_000_000)
                        try await engine.ensureRunning(preset: preset, settings: settings, progress: progress)
                        attempts -= 1
                        messages = baseMessages
                        continue
                    }
                    throw err
                }
                lastRaw = raw
                if let p = VerdictParser.parse(raw) {
                    parsed = p
                    break
                }
                messages = baseMessages + [
                    ["role": "assistant", "content": raw],
                    ["role": "user", "content": Prompts.retrySuffix]
                ]
            }

            if let p = parsed {
                cps.append(CheckpointVerdict(name: point,
                                             verdict: p.verdict,
                                             reason: p.reason,
                                             evidence: p.evidence,
                                             confidence: p.confidence,
                                             attempts: attempts,
                                             raw: lastRaw))
            } else {
                cps.append(CheckpointVerdict(name: point,
                                             verdict: .uncertain,
                                             reason: "模型输出无法解析为判定 JSON，已标存疑待人工复核",
                                             evidence: [],
                                             confidence: nil,
                                             attempts: attempts,
                                             raw: lastRaw))
            }
        }

        // 4. 汇总 + 落库 + 报告
        let overall = VerdictAggregator.overall(cps.map { $0.verdict })
        var run = TestRun(id: runID,
                          caseID: testCase.id,
                          caseTitle: testCase.title,
                          modelID: preset.id,
                          modelName: preset.displayName,
                          startedAt: started,
                          durationSec: Date().timeIntervalSince(started),
                          overall: overall,
                          checkpoints: cps,
                          evidence: media.evidence,
                          reportPath: nil,
                          source: source,
                          client: client)
        let reportURL = ReportWriter.write(run: run, testCase: testCase, to: runDir)
        run.reportPath = reportURL?.path
        run.durationSec = Date().timeIntervalSince(started)
        store.saveRun(run)
        progress?("完成：\(overall.displayName)")
        return run
    }

    // MARK: - 证据预处理

    private struct PreparedMedia {
        var parts: [[String: Any]] = []
        var evidence: [EvidenceItem] = []
        var summary: String = ""
    }

    private func prepareMedia(testCase: TestCase,
                              preset: ModelPreset,
                              evidenceDir: URL,
                              progress: ProgressHandler?) async throws -> PreparedMedia {
        var media = PreparedMedia()
        var summaryLines: [String] = []
        let whisper = WhisperCLI(settings: settings)
        var imgIndex = 0, audioIndex = 0, videoIndex = 0, frameIndex = 0

        // 图片
        for a in testCase.attachments where a.kind == .image {
            do {
                let p = try ImagePrep.prepare(path: a.path, maxEdge: settings.maxImageEdge)
                imgIndex += 1
                let label = "图\(imgIndex)"
                let copy = evidenceDir.appendingPathComponent(String(format: "img_%02d.jpg", imgIndex))
                try? p.data.write(to: copy)
                media.parts.append(LlamaClient.imagePart(dataURL: p.dataURL))
                media.evidence.append(EvidenceItem(kind: "image",
                                                   label: "\(label)（\(a.fileName)）",
                                                   path: a.path,
                                                   detail: "\(p.width)x\(p.height)"))
                summaryLines.append("- \(label)：附件「\(a.fileName)」，\(p.width)x\(p.height)（已缩放到长边≤\(settings.maxImageEdge)）")
            } catch {
                summaryLines.append("- 图片「\(a.fileName)」读取失败：\(error.localizedDescription)")
            }
        }

        // 音频
        for a in testCase.attachments where a.kind == .audio {
            audioIndex += 1
            let label = "音频\(audioIndex)"
            do {
                let wav = try AudioPrep.wav16kMono(from: a.path, ffmpeg: settings.resolvedFfmpegPath)
                let dur = AudioPrep.duration(of: wav.path, ffmpeg: settings.resolvedFfmpegPath)
                var desc = "- \(label)：附件「\(a.fileName)」，时长 \(String(format: "%.1f", dur)) 秒"
                if preset.supportsAudio {
                    let data = try Data(contentsOf: wav)
                    media.parts.append(LlamaClient.audioPart(wavBase64: data.base64EncodedString()))
                    desc += "，已把音频直接输入模型"
                    media.evidence.append(EvidenceItem(kind: "audio", label: "\(label)（\(a.fileName)）", path: a.path, detail: String(format: "%.1f 秒", dur)))
                } else {
                    desc += "（当前模型不能直听，改用语音转写）"
                }
                summaryLines.append(desc)
                if whisper.isAvailable {
                    if let segs = try? whisper.transcribe(wav: wav), !segs.isEmpty {
                        let text = WhisperCLI.format(segs)
                        media.evidence.append(EvidenceItem(kind: "transcript", label: "\(label) 转写（whisper）", detail: text))
                        summaryLines.append("\(label) 语音转写：\n\(text)")
                    }
                }
                if !preset.supportsAudio && !whisper.isAvailable {
                    summaryLines.append("\(label) 当前模型不支持音频且本地转写不可用，无法获取音频内容。")
                }
            } catch {
                summaryLines.append("- \(label)「\(a.fileName)」处理失败：\(error.localizedDescription)")
            }
        }

        // 视频
        for a in testCase.attachments where a.kind == .video {
            videoIndex += 1
            let label = "视频\(videoIndex)"
            do {
                let info = try VideoPrep.info(video: a.path, ffmpeg: settings.resolvedFfmpegPath)
                var desc = "- \(label)：附件「\(a.fileName)」，时长 \(String(format: "%.1f", info.durationSec)) 秒，\(info.width)x\(info.height)"
                // 音轨转写（所有模型都用得上：模型直听时作文字辅助，不直听时作唯一声音来源）
                if let wav = try? AudioPrep.wav16kMono(from: a.path, ffmpeg: settings.resolvedFfmpegPath),
                   whisper.isAvailable,
                   let segs = try? whisper.transcribe(wav: wav), !segs.isEmpty {
                    let text = WhisperCLI.format(segs)
                    media.evidence.append(EvidenceItem(kind: "transcript", label: "\(label) 音轨转写（whisper）", detail: text))
                    summaryLines.append("\(label) 音轨转写：\n\(text)")
                }

                let canNativeVideo = preset.supportsVideo && preset.nativeVideoMaxSeconds > 0
                    && info.durationSec > 0 && info.durationSec <= preset.nativeVideoMaxSeconds
                if canNativeVideo {
                    let mp4 = try VideoPrep.ensureMP4(video: a.path, ffmpeg: settings.resolvedFfmpegPath)
                    let data = try Data(contentsOf: URL(fileURLWithPath: mp4))
                    media.parts.append(LlamaClient.videoPart(url: "data:video/mp4;base64," + data.base64EncodedString()))
                    desc += "，已把视频直接输入模型（\(preset.supportsAudio ? "含声音" : "画面")）"
                    media.evidence.append(EvidenceItem(kind: "video", label: "\(label)（\(a.fileName)）", path: a.path, detail: String(format: "%.1f 秒，直喂", info.durationSec)))
                } else {
                    progress?("抽取\(label)关键帧…")
                    let framesDir = evidenceDir.appendingPathComponent("frames_v\(videoIndex)", isDirectory: true)
                    let frames = try await VideoPrep.extractFrames(video: a.path, maxFrames: min(settings.maxFrames, preset.maxVideoFrames), outDir: framesDir)
                    if frames.isEmpty {
                        desc += "，抽帧失败"
                    } else {
                        desc += "，已抽取 \(frames.count) 帧画面"
                        for f in frames {
                            frameIndex += 1
                            let p = try ImagePrep.prepare(path: f.path, maxEdge: settings.maxImageEdge)
                            let m = Int(f.timeSec) / 60
                            let s = f.timeSec.truncatingRemainder(dividingBy: 60)
                            let frameLabel = String(format: "帧%d@%02d:%04.1f", frameIndex, m, s)
                            media.parts.append(LlamaClient.imagePart(dataURL: p.dataURL))
                            media.evidence.append(EvidenceItem(kind: "frame",
                                                               label: "\(frameLabel)（\(labelPrefix(videoIndex))）",
                                                               timeSec: f.timeSec,
                                                               path: f.path,
                                                               detail: "\(p.width)x\(p.height)"))
                            summaryLines.append("- \(frameLabel)：\(label) 的第 \(String(format: "%.1f", f.timeSec)) 秒画面")
                        }
                    }
                }
                summaryLines.append(desc)
            } catch {
                summaryLines.append("- \(label)「\(a.fileName)」处理失败：\(error.localizedDescription)")
            }
        }

        if summaryLines.isEmpty {
            summaryLines = ["（本次没有图片/音频/视频附件，只根据文字描述判定；若证据不足请判 uncertain）"]
        }
        if !media.evidence.isEmpty {
            summaryLines.append("")
            summaryLines.append("证据标识一览：" + media.evidence.map { ev -> String in
                if ev.kind == "frame" || ev.kind == "image" { return String(ev.label.split(separator: "@").first ?? "") }
                return ev.kind == "transcript" ? "音频转写[时:分-时:分]" : ev.label
            }.joined(separator: "、"))
        }
        media.summary = summaryLines.joined(separator: "\n")
        return media
    }

    private func labelPrefix(_ i: Int) -> String { "视频\(i)" }
}