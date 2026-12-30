import SwiftUI
import UniformTypeIdentifiers
import VTCore
import VTInfer
import VTEngine

/// 测试页：左侧填写期望与证据，右侧展示判定结果。
public struct BenchView: View {
    @EnvironmentObject private var state: AppState
    @State private var isDropTargeted = false
    @State private var expectationAttempted = false

    public init() {}

    public var body: some View {
        HSplitView {
            formColumn
                .frame(minWidth: 380, idealWidth: 452, maxWidth: 560)

            resultColumn
                .frame(minWidth: 420, maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color(nsColor: .windowBackgroundColor))
    }

    // MARK: 左侧表单

    private var formColumn: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    environmentIssues
                    titleField
                    expectationField
                    instructionField
                    evidenceSection
                }
                .padding(.horizontal, 22)
                .padding(.top, 16)
                .padding(.bottom, 14)
            }
            .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
                handleDrop(providers)
            }
            .overlay {
                if isDropTargeted {
                    RoundedRectangle(cornerRadius: 10)
                        .stroke(Color.accentColor, lineWidth: 2)
                        .padding(8)
                        .allowsHitTesting(false)
                }
            }

            Divider()
            bottomBar
        }
        .background(Color(nsColor: .windowBackgroundColor))
    }

    @ViewBuilder
    private var environmentIssues: some View {
        if !state.issues.isEmpty {
            VStack(spacing: 6) {
                ForEach(state.issues) { issue in
                    HStack(spacing: 8) {
                        Image(systemName: issue.icon)
                            .font(.system(size: 13))
                            .foregroundStyle(.orange)
                        Text(issue.text)
                            .font(.system(size: 12))
                            .foregroundStyle(.primary)
                            .frame(maxWidth: .infinity, alignment: .leading)

                        if let title = issue.actionTitle, let action = issue.action {
                            Button(title, action: action)
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                        }
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 8)
                    .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 9))
                    .overlay(
                        RoundedRectangle(cornerRadius: 9)
                            .stroke(Color.orange.opacity(0.25), lineWidth: 1)
                    )
                }
            }
        }
    }

    private var titleField: some View {
        VStack(alignment: .leading, spacing: 6) {
            FormLabel("标题", hint: "可选")
            TextField("给这次判定起个名字", text: $state.draft.title)
                .textFieldStyle(.plain)
                .font(.system(size: 13))
                .vouchLensField()
                .disabled(state.isRunning)
        }
    }

    private var expectationField: some View {
        VStack(alignment: .leading, spacing: 6) {
            FormLabel("期望结果", hint: "必填")
            TextEditor(text: $state.draft.expectation)
                .font(.system(size: 13))
                .frame(height: 96)
                .scrollContentBackground(.hidden)
                .vouchLensField(invalid: expectationAttempted && expectationIsEmpty)
                .disabled(state.isRunning)
                .onChange(of: state.draft.expectation) { _, newValue in
                    if !newValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        expectationAttempted = false
                    }
                }
        }
    }

    private var instructionField: some View {
        VStack(alignment: .leading, spacing: 6) {
            FormLabel("步骤", hint: "可选")
            TextEditor(text: $state.draft.instruction)
                .font(.system(size: 13))
                .frame(height: 64)
                .scrollContentBackground(.hidden)
                .vouchLensField()
                .disabled(state.isRunning)
        }
    }

    private var evidenceSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            FormLabel("证据", hint: "图片 · 音频 · 视频")

            if state.draft.attachments.isEmpty {
                Button {
                    state.chooseFiles()
                } label: {
                    HStack(spacing: 9) {
                        Image(systemName: "arrow.up.tray")
                            .font(.system(size: 17))
                            .foregroundStyle(.secondary)
                        Text("把图片、音频或视频拖到这里，或")
                            .font(.system(size: 12.5))
                            .foregroundStyle(.secondary)
                        Text("点按选择")
                            .font(.system(size: 12.5))
                            .foregroundStyle(Color.accentColor)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 16)
                    .background(
                        Color(nsColor: .textBackgroundColor).opacity(isDropTargeted ? 0.75 : 0.35),
                        in: RoundedRectangle(cornerRadius: 10)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 10)
                            .stroke(
                                isDropTargeted ? Color.accentColor : Color(nsColor: .separatorColor),
                                style: StrokeStyle(lineWidth: 1.4, dash: [5, 4])
                            )
                    )
                }
                .buttonStyle(.plain)
                .disabled(state.isRunning)
            } else {
                FlowLayout(spacing: 6) {
                    ForEach(state.draft.attachments) { attachment in
                        evidenceChip(attachment)
                    }
                    addEvidenceButton
                }
            }

            Text("也可以把文件直接拖进来。只填文字没有证据时，模型会判「存疑」。")
                .font(.system(size: 11))
                .foregroundStyle(.tertiary)
                .padding(.leading, 2)
        }
    }

    private func evidenceChip(_ attachment: Attachment) -> some View {
        HStack(spacing: 6) {
            Image(systemName: attachmentIcon(attachment.kind))
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
            Text(middleTruncated(attachment.fileName))
                .font(.system(size: 12))
                .lineLimit(1)
            Button {
                state.removeAttachment(id: attachment.id)
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .disabled(state.isRunning)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 5)
        .background(Color(nsColor: .controlBackgroundColor), in: Capsule())
        .overlay(Capsule().stroke(Color(nsColor: .separatorColor).opacity(0.25), lineWidth: 1))
    }

    private var addEvidenceButton: some View {
        Button {
            state.chooseFiles()
        } label: {
            Text("＋ 添加")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(Color.clear, in: Capsule())
                .overlay(
                    Capsule()
                        .stroke(Color(nsColor: .separatorColor).opacity(0.45), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                )
        }
        .buttonStyle(.plain)
        .disabled(state.isRunning)
    }

    private func attachmentIcon(_ kind: AttachmentKind) -> String {
        switch kind {
        case .image:
            return "photo"
        case .audio:
            return "waveform"
        case .video:
            return "film"
        }
    }

    // MARK: 底部操作区

    private var bottomBar: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text("模型")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)

                if state.availableModels.isEmpty {
                    Text("暂无可用模型")
                        .font(.caption)
                        .foregroundStyle(.orange)
                    Spacer()
                } else {
                    Picker("", selection: $state.selectedModelID) {
                        ForEach(state.availableModels, id: \.id) { model in
                            Text(model.displayName).tag(model.id)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.menu)
                    .frame(maxWidth: 200)
                    .disabled(state.isRunning)
                    Spacer(minLength: 8)
                }

                engineStatus
            }

            if let error = state.lastError {
                HStack(alignment: .top, spacing: 6) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .font(.system(size: 11))
                        .foregroundStyle(.red)
                        .padding(.top, 2)
                    Text(error)
                        .font(.system(size: 11.5))
                        .foregroundStyle(.red)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                    Button {
                        state.lastError = nil
                    } label: {
                        Image(systemName: "xmark")
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .padding(.top, 2)
                }
                .padding(8)
                .background(Color.red.opacity(0.08), in: RoundedRectangle(cornerRadius: 8))
            }

            if state.isRunning {
                HStack(spacing: 8) {
                    ProgressView()
                        .controlSize(.small)
                    Text(state.progressText)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("取消") {
                        state.cancelRun()
                    }
                    .controlSize(.small)
                }
            } else {
                Button {
                    expectationAttempted = expectationIsEmpty
                    state.startRun()
                } label: {
                    Text("开始判定")
                        .font(.system(size: 14.5, weight: .semibold))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 5)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .disabled(expectationIsEmpty || state.availableModels.isEmpty || state.engineBusy)
            }
        }
        .padding(.horizontal, 22)
        .padding(.top, 12)
        .padding(.bottom, 14)
        .background(Color(nsColor: .windowBackgroundColor))
    }

    @ViewBuilder
    private var engineStatus: some View {
        if state.engineBusy {
            HStack(spacing: 5) {
                ProgressView().controlSize(.mini)
                Text("加载中…")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
            }
        } else if let alias = state.engineAlias {
            HStack(spacing: 5) {
                Circle()
                    .fill(.green)
                    .frame(width: 7, height: 7)
                Text(engineDisplayName(for: alias))
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        } else {
            HStack(spacing: 5) {
                Circle()
                    .fill(Color.secondary.opacity(0.45))
                    .frame(width: 7, height: 7)
                Text("引擎未启动")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func engineDisplayName(for alias: String) -> String {
        state.modelStatuses.first { $0.id == alias }?.displayName
            ?? ModelCatalog.preset(id: alias)?.displayName
            ?? alias
    }

    private var expectationIsEmpty: Bool {
        state.draft.expectation.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    // MARK: 右侧结果

    private var resultColumn: some View {
        VStack(spacing: 12) {
            if let runningJob = state.liveJobs.first(where: { $0.status == "running" }) {
                HStack(spacing: 9) {
                    ProgressView().controlSize(.small)
                    Text("AI 正在判定：\(runningJob.title)（\(runningJob.stage)）")
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    AIBadge()
                }
                .padding(11)
                .background(Color.accentColor.opacity(0.10), in: RoundedRectangle(cornerRadius: 10))
                .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.accentColor.opacity(0.22), lineWidth: 1))
                .padding(.horizontal, 22)
                .padding(.top, 14)
            }

            if let run = state.currentResult {
                ScrollView {
                    ResultView(run: run, showRaw: false)
                        .padding(.horizontal, 22)
                        .padding(.vertical, 14)
                }
            } else {
                emptyResult
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(nsColor: .windowBackgroundColor))
    }

    private var emptyResult: some View {
        VStack(spacing: 10) {
            Image(systemName: "sparkle.magnifyingglass")
                .font(.system(size: 42, weight: .light))
                .foregroundStyle(.tertiary)
            Text("判定结果会显示在这里")
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(.secondary)
            Text("填好期望结果和证据，点「开始判定」。")
                .font(.system(size: 12.5))
                .foregroundStyle(.tertiary)
                .multilineTextAlignment(.center)

            VStack(alignment: .leading, spacing: 8) {
                legendRow(.pass, "所有检查点都成立")
                legendRow(.fail, "至少一个检查点不成立")
                legendRow(.uncertain, "证据不足或模型说不准")
            }
            .padding(.top, 8)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(24)
    }

    private func legendRow(_ verdict: Verdict, _ explanation: String) -> some View {
        HStack(spacing: 8) {
            VerdictBadge(verdict: verdict, size: .small)
            Text(explanation)
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
        }
    }

    private func handleDrop(_ providers: [NSItemProvider]) -> Bool {
        guard let provider = providers.first else { return false }

        provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
            let url: URL?
            if let directURL = item as? URL {
                url = directURL
            } else if let data = item as? Data {
                url = URL(dataRepresentation: data, relativeTo: nil)
            } else {
                url = nil
            }

            guard let url else { return }
            Task { @MainActor in
                state.addAttachments(urls: [url])
            }
        }
        return true
    }
}
