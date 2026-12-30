import SwiftUI
import AppKit
import VTCore
import VTMCP
import VTEngine

/// 设置窗口分段。
public enum SettingsTab: String, CaseIterable, Identifiable {
    case models
    case mcp
    case advanced

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .models:
            return "模型"
        case .mcp:
            return "AI 接入"
        case .advanced:
            return "高级"
        }
    }
}

/// 独立设置窗口：模型、MCP 接入与高级引擎参数。
public struct SettingsWindow: View {
    @EnvironmentObject private var state: AppState
    @AppStorage("VouchLens.settingsTab") private var storedTab: String = SettingsTab.models.rawValue
    @State private var draft: AppSettings = .init()
    @State private var savedToast = false
    @State private var copiedToast = false

    public init() {}

    private var tab: SettingsTab {
        get { SettingsTab(rawValue: storedTab) ?? .models }
        set { storedTab = newValue.rawValue }
    }

    public var body: some View {
        VStack(spacing: 0) {
            Picker("", selection: Binding(
                get: { tab },
                set: { storedTab = $0.rawValue }
            )) {
                ForEach(SettingsTab.allCases) { item in
                    Text(item.title).tag(item)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: 330)
            .padding(.top, 12)
            .padding(.bottom, 10)

            Divider()

            ScrollView {
                switch tab {
                case .models:
                    modelsPane
                case .mcp:
                    mcpPane
                case .advanced:
                    advancedPane
                }
            }
        }
        .frame(width: 700, height: 590)
        .background(Color(nsColor: .windowBackgroundColor))
        .navigationTitle("VouchLens 设置")
        .onAppear { draft = state.settings }
        .onChange(of: state.settings) { _, newValue in
            draft = newValue
        }
    }

    // MARK: 模型

    private var modelsPane: some View {
        VStack(alignment: .leading, spacing: 10) {
            sectionTitle("模型（参数均 ≤ 4B，全部在本机运行）")

            ForEach(state.modelStatuses, id: \.id) { model in
                modelCard(model)
            }

            Text("模型下载自 Resources/model_link.json（豆包 CDN → ModelScope → HuggingFace，校验字节数与 SHA-256）。")
                .font(.system(size: 11))
                .foregroundStyle(.tertiary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 4)
        }
        .padding(22)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func modelCard(_ model: EnvironmentInspector.ModelStatus) -> some View {
        Card {
            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 6) {
                        Text(model.displayName)
                            .font(.system(size: 13, weight: .semibold))
                            .lineLimit(1)
                        ForEach(model.capabilities, id: \.self) { capability in
                            TagChip(text: capabilityLabel(capability))
                        }
                    }

                    Text("\(model.params) · \(model.summary)")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                modelStatusControl(model)
            }
        }
    }

    @ViewBuilder
    private func modelStatusControl(_ model: EnvironmentInspector.ModelStatus) -> some View {
        if let download = state.activeDownload, download.modelID == model.id,
           download.state == .downloading || download.state == .verifying {
            VStack(alignment: .trailing, spacing: 5) {
                ProgressView(value: download.fraction)
                    .frame(width: 120)
                HStack(spacing: 8) {
                    Text("\(Int(download.fraction * 100))%")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                    Button("取消") {
                        state.cancelDownload()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }
        } else if model.available {
            HStack(spacing: 5) {
                Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(.green)
                Text("已就绪")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.green)
            }
        } else if model.downloadable {
            HStack(spacing: 9) {
                Text("未下载 · \(formatBytes(model.missingBytes))")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.orange)
                Button("下载") {
                    state.downloadModel(model.id)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        } else {
            Text("不可用")
                .font(.system(size: 11.5))
                .foregroundStyle(.red)
        }
    }

    private func capabilityLabel(_ capability: String) -> String {
        switch capability.lowercased() {
        case "text":
            return "文本"
        case "image", "vision":
            return "图片"
        case "audio":
            return "音频"
        case "video":
            return "视频"
        default:
            return capability
        }
    }

    // MARK: AI 接入

    private var mcpPane: some View {
        VStack(alignment: .leading, spacing: 12) {
            sectionTitle("MCP 服务（给 AI 测试代理调用）")

            Card {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("本地 MCP 服务")
                            .font(.system(size: 13, weight: .semibold))
                        Text("只监听本机 127.0.0.1:\(ControlHub.shared.httpPort)，局域网内其他设备访问不到")
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)

                    mcpStatus
                    Toggle("", isOn: Binding(
                        get: { state.mcpEnabled },
                        set: { state.setMCPEnabled($0) }
                    ))
                    .labelsHidden()
                }
            }

            sectionTitle("stdio 启动命令（复制到客户端的 MCP 配置）")
            Card {
                VStack(alignment: .leading, spacing: 7) {
                    Text("stdio 桥（随 App 打包）：")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)

                    HStack(spacing: 10) {
                        Text(ControlHub.shared.stdioBinaryPath)
                            .font(.system(size: 11.5, design: .monospaced))
                            .textSelection(.enabled)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .frame(maxWidth: .infinity, alignment: .leading)

                        Button(copiedToast ? "已复制" : "复制 MCP 配置") {
                            copyMCPConfig()
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }
            }

            sectionTitle("提供 9 个工具")
            FlowLayout(spacing: 5) {
                ForEach(ToolCatalog.toolNames, id: \.self) { tool in
                    Text(tool)
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 3)
                        .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 5))
                        .overlay(
                            RoundedRectangle(cornerRadius: 5)
                                .stroke(Color(nsColor: .separatorColor).opacity(0.25), lineWidth: 0.5)
                        )
                }
            }

            Text("任何支持 MCP 的 AI 客户端都可以把这些工具接入：状态查询、发起判定、等待/查看/取消、记录与报告、模型列表与下载。服务只监听 127.0.0.1，令牌每次启动随机生成（control.json，0600）。")
                .font(.system(size: 11))
                .foregroundStyle(.tertiary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 2)
        }
        .padding(22)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private var mcpStatus: some View {
        if state.serverRunning {
            HStack(spacing: 5) {
                Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(.green)
                Text("运行中 · 127.0.0.1:\(ControlHub.shared.httpPort)")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.green)
                    .lineLimit(1)
            }
        } else if state.mcpEnabled {
            HStack(spacing: 5) {
                ProgressView().controlSize(.mini)
                Text("正在启动…")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.orange)
            }
        } else {
            HStack(spacing: 5) {
                Circle()
                    .fill(Color.secondary.opacity(0.45))
                    .frame(width: 7, height: 7)
                Text("已关闭（仅本机，不外网）")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
    }

    private func copyMCPConfig() {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(ControlHub.shared.mcpConfigJSON(), forType: .string)

        copiedToast = true
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            copiedToast = false
        }
    }

    // MARK: 高级

    private var advancedPane: some View {
        VStack(alignment: .leading, spacing: 12) {
            sectionTitle("引擎与默认值")

            Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 12) {
                GridRow {
                    textField("引擎二进制", text: $draft.engineBinary)
                    numberField("监听端口", value: $draft.port)
                }
                GridRow {
                    textField("模型根目录", text: $draft.modelsRoot)
                    pickerField("默认模型", selection: $draft.defaultModelID)
                }
                GridRow {
                    numberField("上下文长度", value: $draft.contextLength)
                    numberField("图片长边上限（px）", value: $draft.maxImageEdge)
                }
                GridRow {
                    doubleField("视频帧率", value: $draft.videoFPS)
                    numberField("视频抽帧上限", value: $draft.maxFrames)
                }
                GridRow {
                    doubleField("温度", value: $draft.temperature)
                    Color.clear
                }
            }

            HStack(spacing: 10) {
                Button("保存并应用") {
                    state.applySettings(draft)
                    savedToast = true
                    Task { @MainActor in
                        try? await Task.sleep(nanoseconds: 1_500_000_000)
                        savedToast = false
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.regular)

                Button("停止引擎") {
                    state.stopEngine()
                }
                .buttonStyle(.bordered)
                .controlSize(.regular)

                if savedToast {
                    Label("已保存", systemImage: "checkmark.circle.fill")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.green)
                }

                Spacer()
            }
            .padding(.top, 2)

            Text("wav 转写与抽帧依赖 ffmpeg / whisper-cli（设置项保留在 UserDefaults，本页未暴露的可继续用命令行 vouchlens 修改）。")
                .font(.system(size: 11))
                .foregroundStyle(.tertiary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(22)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func sectionTitle(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 12.5, weight: .semibold))
            .foregroundStyle(.secondary)
            .padding(.top, 4)
            .padding(.bottom, 1)
    }

    private func textField(_ title: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            FormLabel(title)
            TextField("", text: text)
                .textFieldStyle(.plain)
                .font(.system(size: 12.5))
                .vouchLensField()
        }
    }

    private func numberField(_ title: String, value: Binding<Int>) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            FormLabel(title)
            TextField("", value: value, format: .number)
                .textFieldStyle(.plain)
                .font(.system(size: 12.5))
                .vouchLensField()
        }
    }

    private func doubleField(_ title: String, value: Binding<Double>) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            FormLabel(title)
            TextField("", value: value, format: .number)
                .textFieldStyle(.plain)
                .font(.system(size: 12.5))
                .vouchLensField()
        }
    }

    private func pickerField(_ title: String, selection: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            FormLabel(title)
            Picker("", selection: selection) {
                ForEach(state.availableModels, id: \.id) { model in
                    Text(model.displayName).tag(model.id)
                }
            }
            .labelsHidden()
            .pickerStyle(.menu)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 7))
            .overlay(
                RoundedRectangle(cornerRadius: 7)
                    .stroke(Color(nsColor: .separatorColor).opacity(0.55), lineWidth: 1)
            )
        }
    }
}
