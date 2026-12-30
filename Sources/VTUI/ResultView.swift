import SwiftUI
import AppKit
import VTCore

/// 单次判定结果：总判定、检查点、证据与报告入口。
public struct ResultView: View {
    public let run: TestRun
    public let showRaw: Bool

    @State private var rawExpanded: Bool

    public init(run: TestRun, showRaw: Bool = false) {
        self.run = run
        self.showRaw = showRaw
        _rawExpanded = State(initialValue: showRaw)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            headerCard
            checkpointsSection
            evidenceSection
            reportFooter
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var headerCard: some View {
        Card {
            HStack(alignment: .top, spacing: 12) {
                VerdictBadge(verdict: run.overall, size: .large)

                VStack(alignment: .leading, spacing: 4) {
                    Text(run.caseTitle.isEmpty ? "未命名判定" : run.caseTitle)
                        .font(.system(size: 17, weight: .semibold))
                        .lineLimit(2)
                        .frame(maxWidth: .infinity, alignment: .leading)

                    HStack(spacing: 6) {
                        Text(metaText)
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                        if run.isFromMCP {
                            AIBadge()
                        }
                    }
                }

                Spacer(minLength: 8)
            }
        }
    }

    private var metaText: String {
        let model = run.modelName.isEmpty ? run.modelID : run.modelName
        return "\(model) · \(formatDuration(run.durationSec)) · \(formatTime(run.startedAt))"
    }

    private var checkpointsSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("检查点 · \(run.checkpoints.count)")
                .font(.system(size: 12.5, weight: .semibold))
                .foregroundStyle(.secondary)
                .padding(.leading, 2)

            if run.checkpoints.isEmpty {
                Card {
                    Text("没有可展示的检查点。")
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                }
            } else {
                ForEach(Array(run.checkpoints.enumerated()), id: \.element.id) { index, checkpoint in
                    checkpointCard(index: index + 1, checkpoint: checkpoint)
                }
            }
        }
    }

    private func checkpointCard(index: Int, checkpoint: CheckpointVerdict) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Text("\(index)")
                .font(.system(size: 11, weight: .semibold).monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(width: 20, height: 20)
                .background(Color.secondary.opacity(0.12), in: Circle())
                .padding(.top, 1)

            VStack(alignment: .leading, spacing: 5) {
                HStack(alignment: .center, spacing: 8) {
                    VerdictBadge(verdict: checkpoint.verdict, size: .small)
                    Text(checkpoint.name)
                        .font(.system(size: 13, weight: .semibold))
                        .lineLimit(2)
                        .frame(maxWidth: .infinity, alignment: .leading)

                    if let confidence = checkpoint.confidence {
                        Text("置信度 \(String(format: "%.0f%%", confidence * 100))")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                }

                Text(checkpoint.reason)
                    .font(.system(size: 13))
                    .foregroundStyle(.primary.opacity(0.92))
                    .fixedSize(horizontal: false, vertical: true)

                if !checkpoint.evidence.isEmpty {
                    HStack(alignment: .top, spacing: 5) {
                        Image(systemName: "link")
                            .font(.system(size: 10))
                            .foregroundStyle(.secondary)
                            .padding(.top, 2)
                        Text("依据：\(checkpoint.evidence.joined(separator: "、"))")
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }

                if showRaw, let raw = checkpoint.raw, !raw.isEmpty {
                    DisclosureGroup(isExpanded: $rawExpanded) {
                        Text(raw)
                            .font(.system(size: 11, design: .monospaced))
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(8)
                            .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 6))
                    } label: {
                        Text("模型原始输出")
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
        .padding(.leading, 12)
        .padding(.trailing, 14)
        .padding(.vertical, 11)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .stroke(Color(nsColor: .separatorColor).opacity(0.18), lineWidth: 1)
        )
        .overlay(alignment: .leading) {
            RoundedRectangle(cornerRadius: 10)
                .fill(checkpoint.verdict.color)
                .frame(width: 3)
        }
    }

    private var evidenceSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("证据 · \(run.evidence.count)")
                .font(.system(size: 12.5, weight: .semibold))
                .foregroundStyle(.secondary)
                .padding(.leading, 2)

            if run.evidence.isEmpty {
                Card {
                    Text("本次没有附带证据文件。")
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                }
            } else {
                let media = run.evidence.filter {
                    $0.kind == "image" || $0.kind == "frame" ||
                    $0.kind == "audio" || $0.kind == "video"
                }
                let transcripts = run.evidence.filter { $0.kind == "transcript" }

                if !media.isEmpty {
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 210, maximum: 240), spacing: 10)],
                        alignment: .leading,
                        spacing: 10
                    ) {
                        ForEach(media) { item in
                            mediaCard(item)
                        }
                    }
                }

                ForEach(transcripts) { item in
                    transcriptCard(item)
                }
            }
        }
    }

    private func mediaCard(_ item: EvidenceItem) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            mediaPreview(item)
                .frame(width: 224, height: 126)
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 7))
                .clipShape(RoundedRectangle(cornerRadius: 7))

            HStack(spacing: 6) {
                Text(fileName(for: item))
                    .font(.system(size: 11))
                    .foregroundStyle(.primary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer(minLength: 4)
                Text(item.detail ?? kindName(item.kind))
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
        .padding(8)
        .frame(width: 240, alignment: .leading)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .stroke(Color(nsColor: .separatorColor).opacity(0.18), lineWidth: 1)
        )
    }

    @ViewBuilder
    private func mediaPreview(_ item: EvidenceItem) -> some View {
        if let path = item.path, item.kind == "image" || item.kind == "frame",
           let image = NSImage(contentsOfFile: path) {
            Button {
                openFile(path)
            } label: {
                Image(nsImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .frame(maxWidth: 224, maxHeight: 126)
            }
            .buttonStyle(.plain)
            .help("点击用系统预览打开")
        } else if let path = item.path,
                  item.kind == "audio" || item.kind == "video" {
            Button {
                openFile(path)
            } label: {
                ZStack {
                    Color(nsColor: .textBackgroundColor)
                    Image(systemName: "play.circle.fill")
                        .font(.system(size: 34))
                        .foregroundStyle(.secondary)
                }
            }
            .buttonStyle(.plain)
            .help("点击打开原文件")
        } else {
            VStack(spacing: 5) {
                Image(systemName: placeholderIcon(item.kind))
                    .font(.system(size: 24))
                    .foregroundStyle(.tertiary)
                Text("文件不可用")
                    .font(.system(size: 10.5))
                    .foregroundStyle(.tertiary)
            }
        }
    }

    private func transcriptCard(_ item: EvidenceItem) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Image(systemName: "text.quote")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                Text(item.label)
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(.secondary)
            }

            Text(item.detail ?? item.label)
                .font(.system(size: 11.5))
                .foregroundStyle(.primary.opacity(0.88))
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(8)
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 7))
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .stroke(Color(nsColor: .separatorColor).opacity(0.18), lineWidth: 1)
        )
    }

    private var reportFooter: some View {
        HStack(spacing: 10) {
            if let reportPath = run.reportPath, FileManager.default.fileExists(atPath: reportPath) {
                Button {
                    openFile(reportPath)
                } label: {
                    Label("打开报告", systemImage: "doc.text")
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                Button {
                    revealInFinder(reportPath)
                } label: {
                    Label("在访达中显示", systemImage: "folder")
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
            Spacer()
        }
    }

    private func fileName(for item: EvidenceItem) -> String {
        if let path = item.path {
            return (path as NSString).lastPathComponent
        }
        return item.label
    }

    private func kindName(_ kind: String) -> String {
        switch kind {
        case "image", "frame":
            return "图片"
        case "audio":
            return "音频"
        case "video":
            return "视频"
        case "transcript":
            return "转写"
        default:
            return "证据"
        }
    }

    private func placeholderIcon(_ kind: String) -> String {
        switch kind {
        case "audio":
            return "waveform"
        case "video":
            return "film"
        case "transcript":
            return "text.quote"
        default:
            return "photo"
        }
    }

    private func openFile(_ path: String) {
        NSWorkspace.shared.open(URL(fileURLWithPath: path))
    }

    private func revealInFinder(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }
}
