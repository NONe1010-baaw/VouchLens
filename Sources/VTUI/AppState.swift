import Foundation
import SwiftUI
import AppKit
import Combine
import UniformTypeIdentifiers
import VTCore
import VTInfer
import VTEngine

/// 系统权限类型。
public enum PermissionKind: String, Sendable {
    case microphone
    case screenRecording
    case accessibility
}

/// 主窗口侧边栏页面。
public enum SidebarPage: String, CaseIterable, Identifiable {
    case bench = "bench"
    case history = "history"

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .bench:
            return "测试"
        case .history:
            return "记录"
        }
    }

    public var icon: String {
        switch self {
        case .bench:
            return "checklist"
        case .history:
            return "clock.arrow.circlepath"
        }
    }
}

/// 测试页环境检查提示。
public struct EnvIssue: Identifiable {
    public let id: String
    public let icon: String
    public let text: String
    public let actionTitle: String?
    public let action: (() -> Void)?

    public init(
        id: String,
        icon: String,
        text: String,
        actionTitle: String? = nil,
        action: (() -> Void)? = nil
    ) {
        self.id = id
        self.icon = icon
        self.text = text
        self.actionTitle = actionTitle
        self.action = action
    }
}

/// 主界面状态与所有用户操作入口。
@MainActor
public final class AppState: ObservableObject {
    @Published public var settings: AppSettings
    @Published public var draft: TestCase
    @Published public var selectedModelID: String
    @Published public var selectedPage: SidebarPage = .bench
    @Published public var runs: [TestRun] = []
    @Published public var liveJobs: [RunCoordinator.JobSnapshot] = []
    @Published public var currentResult: TestRun?
    @Published public var isRunning = false
    @Published public var progressText = ""
    @Published public var lastError: String?
    @Published public var engineAlias: String?
    @Published public var engineBusy = false
    @Published public var modelStatuses: [EnvironmentInspector.ModelStatus] = []
    @Published public var activeDownload: DownloadSnapshot?
    @Published public var mcpEnabled: Bool
    @Published public var serverRunning: Bool

    private let store = Store.shared
    private var currentRunID: String?
    private var didBootstrap = false
    private var cancellables = Set<AnyCancellable>()
    private var runRefreshWorkItem: DispatchWorkItem?

    private static let defaultTitleFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateFormat = "MM-dd HH:mm"
        return formatter
    }()

    public init() {
        let loadedSettings = AppSettings.load()
        settings = loadedSettings
        draft = TestCase()
        selectedModelID = Self.initialModelID(settings: loadedSettings)
        runs = store.loadRuns(limit: 200)
        modelStatuses = EnvironmentInspector.modelStatuses(settings: loadedSettings)
        mcpEnabled = loadedSettings.mcpEnabled
        serverRunning = ControlHub.shared.serverRunning
    }

    private static func initialModelID(settings: AppSettings) -> String {
        let available = ModelCatalog.available(settings: settings)
        if available.contains(where: { $0.id == settings.defaultModelID }) {
            return settings.defaultModelID
        }
        return available.first?.id ?? settings.defaultModelID
    }

    // MARK: - 启动与刷新

    public func bootstrap() async {
        if !didBootstrap {
            didBootstrap = true
            setupSubscriptions()
        }

        refreshRuns()
        await refreshEnvironment()
        await refreshLiveJobs()
    }

    public func refreshEnvironment() async {
        modelStatuses = EnvironmentInspector.modelStatuses(settings: settings)
        engineAlias = await EngineManager.shared.readyAlias(settings: settings)
        serverRunning = ControlHub.shared.serverRunning

        if let firstAvailable = availableModels.first?.id,
           !availableModels.contains(where: { $0.id == selectedModelID }) {
            selectedModelID = firstAvailable
        }
    }

    public func refreshRuns() {
        runs = store.loadRuns(limit: 200)
    }

    public func refreshLiveJobs() async {
        liveJobs = await RunCoordinator.shared.liveJobs()
    }

    private func setupSubscriptions() {
        NotificationCenter.default.publisher(for: .vouchLensRunsChanged)
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in
                guard let self else { return }
                Task { await self.refreshLiveJobs() }
                scheduleRunsRefresh()
            }
            .store(in: &cancellables)

        ModelDownloadManager.shared.$active
            .receive(on: RunLoop.main)
            .sink { [weak self] snapshot in
                guard let self else { return }
                activeDownload = snapshot

                if snapshot?.state == .ready {
                    Task { [weak self] in
                        try? await Task.sleep(nanoseconds: 300_000_000)
                        await self?.refreshEnvironment()
                    }
                } else if snapshot?.state == .failed, let error = snapshot?.error {
                    lastError = error
                }
            }
            .store(in: &cancellables)
    }

    private func scheduleRunsRefresh() {
        runRefreshWorkItem?.cancel()
        let workItem = DispatchWorkItem { [weak self] in
            self?.refreshRuns()
        }
        runRefreshWorkItem = workItem
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25, execute: workItem)
    }

    // MARK: - 附件与草稿

    public func addAttachments(urls: [URL]) {
        var unsupportedNames: [String] = []
        var copyErrors: [String] = []

        for url in urls {
            let accessGranted = url.startAccessingSecurityScopedResource()
            defer {
                if accessGranted {
                    url.stopAccessingSecurityScopedResource()
                }
            }

            let ext = url.pathExtension.lowercased()
            let kind: AttachmentKind?
            if ["png", "jpg", "jpeg", "webp", "heic", "gif"].contains(ext) {
                kind = .image
            } else if ["wav", "mp3", "m4a", "aiff", "aif", "flac"].contains(ext) {
                kind = .audio
            } else if ["mp4", "mov", "m4v", "mkv", "webm"].contains(ext) {
                kind = .video
            } else {
                kind = nil
            }

            guard let kind else {
                unsupportedNames.append(url.lastPathComponent)
                continue
            }

            let destination = AppPaths.attachmentsDir
                .appendingPathComponent("\(UUID().uuidString.prefix(8))_\(url.lastPathComponent)")

            do {
                if FileManager.default.fileExists(atPath: destination.path) {
                    try FileManager.default.removeItem(at: destination)
                }
                try FileManager.default.copyItem(at: url, to: destination)
                draft.attachments.append(
                    Attachment(path: destination.path, kind: kind)
                )
            } catch {
                copyErrors.append("\(url.lastPathComponent)：\(error.localizedDescription)")
            }
        }

        if !unsupportedNames.isEmpty {
            lastError = "已忽略不支持的文件：\(unsupportedNames.joined(separator: "、"))"
        } else if !copyErrors.isEmpty {
            lastError = "添加附件失败：\(copyErrors.joined(separator: "；"))"
        }

        if !draft.attachments.isEmpty {
            draft.updatedAt = Date()
        }
    }

    public func removeAttachment(id: String) {
        draft.attachments.removeAll { $0.id == id }
        draft.updatedAt = Date()
    }

    public func clearDraft() {
        draft = TestCase()
    }

    public func chooseFiles() {
        let panel = NSOpenPanel()
        panel.title = "选择图片、音频或视频证据"
        panel.message = "可多选；也可以把文件直接拖到证据区域。"
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        panel.allowedContentTypes = [.image, .audio, .movie]

        guard panel.runModal() == .OK else { return }
        addAttachments(urls: panel.urls)
    }

    // MARK: - 运行控制

    public func startRun() {
        guard !isRunning else { return }

        let trimmedExpectation = draft.expectation.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedExpectation.isEmpty else {
            lastError = "请填写期望结果。"
            return
        }

        var runCase = draft
        if runCase.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            runCase.title = "用例 " + Self.defaultTitleFormatter.string(from: Date())
        }
        runCase.updatedAt = Date()
        draft = runCase
        store.saveCase(runCase)
        settings.save()

        let modelID = selectedModelID
        lastError = nil
        progressText = "正在提交任务…"

        Task {
            do {
                let runID = try await RunCoordinator.shared.enqueue(
                    testCase: runCase,
                    modelID: modelID,
                    source: "ui",
                    client: nil,
                    settings: settings
                ) { message in
                    Task { @MainActor in
                        self.progressText = message
                    }
                }

                currentRunID = runID
                isRunning = true
                engineBusy = true
                progressText = "排队中…"

                let job = await RunCoordinator.shared.wait(runID: runID, timeout: 7200)

                guard let job else {
                    progressText = "判定仍在后台进行，可稍后在「记录」中查看。"
                    await refreshLiveJobs()
                    return
                }

                await MainActor.run {
                    if job.status == "completed" {
                        currentResult = job.run
                        isRunning = false
                        engineBusy = false
                        progressText = ""
                        refreshRuns()
                    } else if job.status == "failed" {
                        isRunning = false
                        engineBusy = false
                        progressText = ""
                        lastError = job.errorMessage ?? "判定失败，请查看引擎日志。"
                        refreshRuns()
                    } else if job.status == "cancelled" {
                        isRunning = false
                        engineBusy = false
                        progressText = "已取消"
                        refreshRuns()
                    } else {
                        progressText = job.stage.isEmpty ? "判定进行中…" : job.stage
                    }
                }
            } catch let error as RunCoordinator.EnqueueError {
                await MainActor.run {
                    isRunning = false
                    engineBusy = false
                    progressText = ""
                    lastError = "判定队列已满，请等当前任务结束或点取消"
                }
                _ = error
            } catch {
                await MainActor.run {
                    isRunning = false
                    engineBusy = false
                    progressText = ""
                    lastError = error.localizedDescription
                }
            }
        }
    }

    public func cancelRun() {
        guard let runID = currentRunID else { return }
        progressText = "正在取消…"

        Task {
            _ = await RunCoordinator.shared.cancel(runID: runID)
        }
    }

    // MARK: - 模型下载与引擎

    public func downloadModel(_ id: String) {
        let result = ModelDownloadManager.shared.start(modelID: id, settings: settings)
        if case .failure(let error) = result {
            lastError = error.localizedDescription
        }
    }

    public func cancelDownload() {
        ModelDownloadManager.shared.cancel()
    }

    public func stopEngine() {
        Task {
            EngineManager.shared.stop()
            engineBusy = false
            await refreshEnvironment()
        }
    }

    public func setDefaultModelFromSelection() {
        settings.defaultModelID = selectedModelID
        settings.save()
    }

    // MARK: - 权限与 MCP

    public func requestPermission(_ kind: PermissionKind) {
        switch kind {
        case .microphone:
            Task { @MainActor [weak self] in
                _ = await PermissionChecker.requestMicrophone()
                try? await Task.sleep(nanoseconds: 800_000_000)
                await self?.refreshEnvironment()
            }
        case .screenRecording:
            _ = PermissionChecker.requestScreenRecording()
            PermissionChecker.openSystemSettings(.screenRecording)
            schedulePermissionRefresh(after: 1.2)
        case .accessibility:
            PermissionChecker.promptAccessibility()
            PermissionChecker.openSystemSettings(.accessibility)
            schedulePermissionRefresh(after: 1.2)
        }
    }

    private func schedulePermissionRefresh(after seconds: TimeInterval) {
        Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
            await self?.refreshEnvironment()
        }
    }

    public func setMCPEnabled(_ enabled: Bool) {
        mcpEnabled = enabled
        settings.mcpEnabled = enabled
        settings.save()

        ControlHub.shared.applyMCPEnabled(enabled)
        serverRunning = ControlHub.shared.serverRunning

        Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 500_000_000)
            await self?.refreshEnvironment()
        }
    }

    public func applySettings(_ newSettings: AppSettings) {
        settings = newSettings
        newSettings.save()

        let statuses = EnvironmentInspector.modelStatuses(settings: newSettings)
        modelStatuses = statuses
        if let firstAvailable = statuses.first(where: { $0.available })?.id,
           !statuses.contains(where: { $0.id == selectedModelID && $0.available }) {
            selectedModelID = firstAvailable
        }

        Task {
            await refreshEnvironment()
        }
    }

    // MARK: - 记录删除

    public func deleteRun(id: String) {
        store.deleteRun(id: id)
        refreshRuns()
        if currentResult?.id == id {
            currentResult = nil
        }
    }

    // MARK: - 派生状态

    public var availableModels: [EnvironmentInspector.ModelStatus] {
        modelStatuses.filter(\.available)
    }

    public var issues: [EnvIssue] {
        var result: [EnvIssue] = []

        for model in modelStatuses {
            guard model.downloadable, !model.available else { continue }

            let isDownloading = activeDownload?.modelID == model.id
                && (activeDownload?.state == .downloading || activeDownload?.state == .verifying)

            if isDownloading, let progress = activeDownload {
                result.append(
                    EnvIssue(
                        id: "model-\(model.id)",
                        icon: "arrow.down.circle",
                        text: "正在下载 \(model.displayName) · \(Int(progress.fraction * 100))%"
                    )
                )
            } else {
                result.append(
                    EnvIssue(
                        id: "model-\(model.id)",
                        icon: "arrow.down.circle",
                        text: "模型未下载 · \(model.displayName)（缺 \(formatBytes(model.missingBytes))）",
                        actionTitle: "下载"
                    ) { [weak self] in
                        self?.downloadModel(model.id)
                    }
                )
            }
        }

        return result
    }
}
