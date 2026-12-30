import Foundation
import VTCore
import VTInfer

public extension Notification.Name {
    /// 判定任务状态变化（入队 / 进度 / 完成 / 取消），在主线程发出
    static let vouchLensRunsChanged = Notification.Name("VouchLens.runsChanged")
}

/// 判定任务调度器：并发 1、FIFO 队列最多 4、可等待、可取消。UI 与 MCP 共用同一个队列。
public actor RunCoordinator {
    public static let shared = RunCoordinator()
    public static let maxQueue = 4
    public static let finishedRetain = 60

    public struct JobSnapshot: Sendable {
        public var id: String
        public var title: String
        public var modelID: String
        public var source: String
        public var client: String?
        public var status: String        // queued / running / completed / failed / cancelled
        public var stage: String
        public var createdAt: Date
        public var startedAt: Date?
        public var finishedAt: Date?
        public var run: TestRun?
        public var errorCode: String?
        public var errorMessage: String?

        public var isFinished: Bool { status == "completed" || status == "failed" || status == "cancelled" }
    }

    public struct EnqueueError: Error, LocalizedError, Sendable {
        public var activeRunID: String?
        public var activeTitle: String?
        public var errorDescription: String? {
            "判定队列已满（1 个运行中 + \(RunCoordinator.maxQueue) 个排队）。运行中的任务：\(activeTitle ?? activeRunID ?? "未知")"
        }
    }

    private struct JobInternal {
        var id: String
        var title: String
        var modelID: String
        var source: String
        var client: String?
        var status: String
        var stage: String
        var createdAt: Date
        var startedAt: Date?
        var finishedAt: Date?
        var run: TestRun?
        var errorCode: String?
        var errorMessage: String?

        var isFinished: Bool { status == "completed" || status == "failed" || status == "cancelled" }

        var snapshot: JobSnapshot {
            JobSnapshot(id: id, title: title, modelID: modelID, source: source, client: client, status: status,
                        stage: stage, createdAt: createdAt, startedAt: startedAt, finishedAt: finishedAt,
                        run: run, errorCode: errorCode, errorMessage: errorMessage)
        }
    }

    private var jobs: [String: JobInternal] = [:]
    private var finishedOrder: [String] = []
    private var queue: [String] = []
    private var runningID: String?
    private var tasks: [String: Task<Void, Never>] = [:]
    private var cancelRequested: Set<String> = []
    private var pendingCases: [String: TestCase] = [:]
    private var pendingSettings: [String: AppSettings] = [:]
    private var progressHandlers: [String: @Sendable (String) -> Void] = [:]

    public init() {}

    // MARK: - 入队 / 取消 / 查询

    @discardableResult
    public func enqueue(testCase: TestCase,
                        modelID: String,
                        source: String = "ui",
                        client: String? = nil,
                        settings: AppSettings? = nil,
                        progress: (@Sendable (String) -> Void)? = nil) throws -> String {
        if queue.count >= Self.maxQueue {
            let active = runningID.flatMap { jobs[$0] }
            throw EnqueueError(activeRunID: active?.id, activeTitle: active?.title)
        }
        let id = UUID().uuidString
        let title = testCase.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let job = JobInternal(id: id, title: title.isEmpty ? "未命名判定" : title, modelID: modelID, source: source,
                              client: client, status: "queued", stage: "排队中…", createdAt: Date(),
                              startedAt: nil, finishedAt: nil, run: nil, errorCode: nil, errorMessage: nil)
        jobs[id] = job
        queue.append(id)
        pendingCases[id] = testCase
        pendingSettings[id] = settings ?? AppSettings.load()
        if let progress { progressHandlers[id] = progress }
        notifyChanged()
        pump()
        return id
    }

    /// 返回：cancelled（排队中被取消）/ cancelling（运行中，正在取消）/ 已终止状态 / not_found
    public func cancel(runID: String) -> String {
        guard var job = jobs[runID] else { return "not_found" }
        if job.isFinished { return job.status }
        if job.status == "queued" {
            queue.removeAll { $0 == runID }
            job.status = "cancelled"
            job.stage = "已取消"
            job.finishedAt = Date()
            job.errorMessage = "已取消"
            jobs[runID] = job
            cleanup(runID)
            notifyChanged()
            return "cancelled"
        }
        // 运行中
        cancelRequested.insert(runID)
        job.stage = "正在取消…"
        jobs[runID] = job
        tasks[runID]?.cancel()
        Task.detached { [weak self] in
            try? await Task.sleep(nanoseconds: 2_500_000_000)
            guard let self else { return }
            if await self.isStillRunning(runID) {
                // 模型生成中可能不会立刻响应断开：停掉引擎强制断流
                EngineManager.shared.stop()
                try? await Task.sleep(nanoseconds: 4_000_000_000)
                await self.forceCancelFinish(runID)
            }
        }
        notifyChanged()
        return "cancelling"
    }

    public func get(runID: String) -> JobSnapshot? {
        jobs[runID]?.snapshot
    }

    /// 等待任务完成（轮询 120ms）。超时返回当前快照；未知 runID 返回 nil。
    public func wait(runID: String, timeout: TimeInterval) async -> JobSnapshot? {
        let deadline = Date().addingTimeInterval(max(0, timeout))
        while true {
            guard let job = jobs[runID] else { return nil }
            if job.isFinished || Date() >= deadline { return job.snapshot }
            try? await Task.sleep(nanoseconds: 120_000_000)
        }
    }

    /// 未结束的任务（运行中在前，其后按入队顺序排队中）
    public func liveJobs() -> [JobSnapshot] {
        var out: [JobSnapshot] = []
        if let rid = runningID, let j = jobs[rid] { out.append(j.snapshot) }
        for qid in queue {
            if qid == runningID { continue }
            if let j = jobs[qid] { out.append(j.snapshot) }
        }
        return out
    }

    /// 正在运行或队首（用于状态查询）
    public func activeJob() -> JobSnapshot? {
        if let rid = runningID, let j = jobs[rid] { return j.snapshot }
        if let first = queue.first, let j = jobs[first] { return j.snapshot }
        return nil
    }

    // MARK: - 内部

    private func notifyChanged() {
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: .vouchLensRunsChanged, object: nil)
        }
    }

    private func cleanup(_ id: String) {
        pendingCases[id] = nil
        pendingSettings[id] = nil
        progressHandlers[id] = nil
        tasks[id] = nil
        cancelRequested.remove(id)
    }

    private func pump() {
        guard runningID == nil else { return }
        while let next = queue.first {
            queue.removeFirst()
            guard var job = jobs[next], job.status == "queued" else { continue }
            if cancelRequested.contains(next) { cleanup(next); continue }
            guard let tc = pendingCases[next] else {
                job.status = "failed"
                job.errorCode = "internal_error"
                job.errorMessage = "任务用例缺失"
                job.finishedAt = Date()
                jobs[next] = job
                cleanup(next)
                continue
            }
            let settings = pendingSettings[next] ?? AppSettings.load()
            let handler = progressHandlers[next]
            runningID = next
            job.status = "running"
            job.startedAt = Date()
            job.stage = "准备中…"
            jobs[next] = job
            notifyChanged()

            let jobModelID = job.modelID
            let jobSource = job.source
            let jobClient = job.client
            let progressClosure: TestRunner.ProgressHandler = { [weak self] msg in
                handler?(msg)
                guard let self else { return }
                Task { await self.setStage(next, msg) }
            }
            let task = Task.detached(priority: .userInitiated) { [weak self] in
                let runner = TestRunner(settings: settings)
                do {
                    let run = try await runner.run(testCase: tc, modelID: jobModelID, runID: next,
                                                   source: jobSource, client: jobClient, progress: progressClosure)
                    await self?.finish(next, run: run, error: nil, cancelled: false)
                } catch is CancellationError {
                    await self?.finish(next, run: nil, error: nil, cancelled: true)
                } catch {
                    await self?.finish(next, run: nil, error: error, cancelled: Task.isCancelled)
                }
            }
            tasks[next] = task
            return
        }
    }

    private func setStage(_ id: String, _ msg: String) {
        guard var job = jobs[id], job.status == "running" else { return }
        job.stage = msg
        jobs[id] = job
        notifyChanged()
    }

    private func isStillRunning(_ id: String) -> Bool {
        guard let job = jobs[id] else { return false }
        return job.status == "running"
    }

    private func forceCancelFinish(_ id: String) {
        guard let job = jobs[id], job.status == "running" else { return }
        finish(id, run: nil, error: nil, cancelled: true)
    }

    private func finish(_ id: String, run: TestRun?, error: Error?, cancelled: Bool) {
        guard var job = jobs[id], !job.isFinished else { return }
        tasks[id]?.cancel()
        if let run {
            job.status = "completed"
            job.run = run
            job.stage = "完成：\(run.overall.displayName)"
        } else if cancelled || cancelRequested.contains(id) {
            job.status = "cancelled"
            job.stage = "已取消"
            job.errorMessage = "已取消"
            job.errorCode = "cancelled"
        } else {
            job.status = "failed"
            job.stage = "失败"
            job.errorMessage = error?.localizedDescription ?? "未知错误"
            job.errorCode = "internal_error"
        }
        job.finishedAt = Date()
        jobs[id] = job
        cleanup(id)
        if runningID == id { runningID = nil }
        finishedOrder.append(id)
        while finishedOrder.count > Self.finishedRetain {
            let old = finishedOrder.removeFirst()
            jobs[old] = nil
        }
        notifyChanged()
        pump()
    }
}