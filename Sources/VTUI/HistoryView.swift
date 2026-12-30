import SwiftUI
import VTCore
import VTEngine

/// 记录页：左侧运行任务与历史，右侧复用判定详情。
public struct HistoryView: View {
    @EnvironmentObject private var state: AppState
    @State private var selectedRunID: String?

    public init() {}

    private var selectedRun: TestRun? {
        state.runs.first { $0.id == selectedRunID }
    }

    public var body: some View {
        HSplitView {
            leftColumn
                .frame(minWidth: 260, idealWidth: 296, maxWidth: 340)

            rightColumn
                .frame(minWidth: 420, maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .onAppear(perform: selectFirstIfNeeded)
        .onChange(of: state.runs.map(\.id)) { _, _ in
            selectFirstIfNeeded()
        }
    }

    private var leftColumn: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline) {
                Text("记录")
                    .font(.system(size: 17, weight: .semibold))
                Spacer()
                Text("\(state.runs.count) 条")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 18)
            .padding(.top, 16)
            .padding(.bottom, 10)

            if state.runs.isEmpty && state.liveJobs.isEmpty {
                VStack(spacing: 9) {
                    Image(systemName: "clock.arrow.circlepath")
                        .font(.system(size: 34, weight: .light))
                        .foregroundStyle(.tertiary)
                    Text("还没有判定记录")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 6) {
                        ForEach(state.liveJobs, id: \.id) { job in
                            liveJobRow(job)
                        }

                        ForEach(state.runs) { run in
                            historyRow(run)
                        }
                    }
                    .padding(.horizontal, 8)
                    .padding(.bottom, 14)
                }
            }
        }
        .background(Color(nsColor: .windowBackgroundColor))
    }

    private func liveJobRow(_ job: RunCoordinator.JobSnapshot) -> some View {
        HStack(alignment: .top, spacing: 9) {
            Group {
                if job.status == "running" {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Image(systemName: "clock")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                }
            }
            .frame(width: 16, height: 16)

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 5) {
                    Text(job.title)
                        .font(.system(size: 13, weight: .medium))
                        .lineLimit(1)
                    if job.source == "mcp" {
                        AIBadge()
                    }
                }

                Text("AI · \(job.stage.isEmpty ? "排队中" : job.stage)")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 0)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.secondary.opacity(0.055), in: RoundedRectangle(cornerRadius: 8))
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(
                    Color(nsColor: .separatorColor).opacity(0.35),
                    style: StrokeStyle(lineWidth: 1, dash: [3, 3])
                )
        )
    }

    private func historyRow(_ run: TestRun) -> some View {
        let isSelected = selectedRunID == run.id

        return Button {
            selectedRunID = run.id
        } label: {
            HStack(alignment: .top, spacing: 9) {
                Image(systemName: run.overall.icon)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(run.overall.color)
                    .frame(width: 16, height: 16)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 5) {
                        Text(run.caseTitle.isEmpty ? "未命名判定" : run.caseTitle)
                            .font(.system(size: 13, weight: .medium))
                            .lineLimit(1)
                            .foregroundStyle(.primary)
                        if run.isFromMCP {
                            AIBadge()
                        }
                    }

                    Text("\(formatTime(run.startedAt)) · \(run.modelName.isEmpty ? run.modelID : run.modelName)")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                isSelected ? Color.accentColor.opacity(0.12) : Color.clear,
                in: RoundedRectangle(cornerRadius: 8)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button(role: .destructive) {
                state.deleteRun(id: run.id)
            } label: {
                Text("删除")
            }
        }
    }

    @ViewBuilder
    private var rightColumn: some View {
        if let run = selectedRun {
            ScrollView {
                ResultView(run: run)
                    .padding(.horizontal, 22)
                    .padding(.vertical, 16)
            }
            .background(Color(nsColor: .windowBackgroundColor))
        } else {
            VStack(spacing: 10) {
                Image(systemName: "clock.arrow.circlepath")
                    .font(.system(size: 38, weight: .light))
                    .foregroundStyle(.tertiary)
                Text("选择左侧一条记录查看判定详情与证据")
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(nsColor: .windowBackgroundColor))
        }
    }

    private func selectFirstIfNeeded() {
        if let selectedID = selectedRunID,
               state.runs.contains(where: { $0.id == selectedID }) {
            return
        }
        selectedRunID = state.runs.first?.id
    }
}
