import SwiftUI
import VTCore

/// 格式化字节数：≥1 GB 保留一位小数，其余按 MB 整数显示。
public func formatBytes(_ bytes: Int64) -> String {
    let mb = Double(bytes) / 1_048_576
    if mb >= 1024 {
        return String(format: "%.1f GB", mb / 1024)
    }
    return String(format: "%.0f MB", mb)
}

/// 判定耗时文案。
public func formatDuration(_ seconds: Double) -> String {
    String(format: "%.1f 秒", seconds)
}

private let vouchLensTimeFormatter: DateFormatter = {
    let formatter = DateFormatter()
    formatter.dateFormat = "MM-dd HH:mm"
    return formatter
}()

/// 记录与结果页统一使用的短时间格式。
public func formatTime(_ date: Date) -> String {
    vouchLensTimeFormatter.string(from: date)
}

/// 文件名过长时保留首尾，中间用省略号截断。
public func middleTruncated(_ text: String, maxCharacters: Int = 24) -> String {
    guard text.count > maxCharacters else { return text }
    let keep = max(1, (maxCharacters - 1) / 2)
    return "\(text.prefix(keep))…\(text.suffix(keep))"
}

public extension Verdict {
    /// 判定对应的 SF Symbol。
    var icon: String {
        switch self {
        case .pass:
            return "checkmark.circle.fill"
        case .fail:
            return "xmark.circle.fill"
        case .uncertain:
            return "questionmark.circle.fill"
        }
    }

    /// 判定对应的系统语义色。
    var color: Color {
        switch self {
        case .pass:
            return .green
        case .fail:
            return .red
        case .uncertain:
            return .orange
        }
    }
}

/// 判定徽标：小号用于检查点/列表，大号用于结果标题。
public struct VerdictBadge: View {
    public enum Size {
        case small
        case large
    }

    public let verdict: Verdict
    public let size: Size

    public init(verdict: Verdict, size: Size = .small) {
        self.verdict = verdict
        self.size = size
    }

    public var body: some View {
        HStack(spacing: size == .large ? 6 : 4) {
            Image(systemName: verdict.icon)
                .font(.system(size: size == .large ? 18 : 11.5, weight: .semibold))
            Text(verdict.displayName)
                .font(.system(size: size == .large ? 15 : 11.5, weight: .semibold))
        }
        .foregroundStyle(verdict.color)
        .padding(.horizontal, size == .large ? 10 : 7)
        .padding(.vertical, size == .large ? 5 : 3)
        .background(verdict.color.opacity(0.14), in: Capsule())
    }
}

/// MCP/AI 触发记录的小徽标。
public struct AIBadge: View {
    public init() {}

    public var body: some View {
        Text("AI")
            .font(.system(size: 10.5, weight: .bold))
            .foregroundStyle(Color.accentColor)
            .padding(.horizontal, 4)
            .padding(.vertical, 1.5)
            .background(Color.accentColor.opacity(0.13), in: RoundedRectangle(cornerRadius: 4))
    }
}

/// 模型能力等小标签。
public struct TagChip: View {
    public let text: String

    public init(text: String) {
        self.text = text
    }

    public var body: some View {
        Text(text)
            .font(.system(size: 10.5))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 5)
            .padding(.vertical, 2)
            .background(Color.secondary.opacity(0.10), in: RoundedRectangle(cornerRadius: 4))
            .overlay(
                RoundedRectangle(cornerRadius: 4)
                    .stroke(Color(nsColor: .separatorColor).opacity(0.35), lineWidth: 0.5)
            )
    }
}

/// 界面统一卡片容器：系统控件底色与细描边，不使用玻璃材质。
public struct Card<Content: View>: View {
    private let content: Content

    public init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    public var body: some View {
        content
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .stroke(Color(nsColor: .separatorColor).opacity(0.18), lineWidth: 1)
            )
    }
}

/// 表单字段标题。
struct FormLabel: View {
    let title: String
    let hint: String?

    init(_ title: String, hint: String? = nil) {
        self.title = title
        self.hint = hint
    }

    var body: some View {
        HStack(spacing: 8) {
            Text(title)
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
            Spacer(minLength: 8)
            if let hint {
                Text(hint)
                    .font(.system(size: 11))
                    .foregroundStyle(.tertiary)
            }
        }
    }
}

/// 输入框统一样式。
struct FieldStyle: ViewModifier {
    var invalid: Bool = false

    func body(content: Content) -> some View {
        content
            .padding(8)
            .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 7))
            .overlay(
                RoundedRectangle(cornerRadius: 7)
                    .stroke(
                        invalid ? Color.red : Color(nsColor: .separatorColor).opacity(0.55),
                        lineWidth: invalid ? 1.5 : 1
                    )
            )
    }
}

extension View {
    func vouchLensField(invalid: Bool = false) -> some View {
        modifier(FieldStyle(invalid: invalid))
    }
}

/// 按宽度自动换行的标签布局。
public struct FlowLayout: Layout {
    public var spacing: CGFloat

    public init(spacing: CGFloat = 6) {
        self.spacing = spacing
    }

    public func sizeThatFits(
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) -> CGSize {
        let width = proposal.width ?? 10_000
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0

        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }

        return CGSize(width: width, height: y + rowHeight)
    }

    public func placeSubviews(
        in bounds: CGRect,
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) {
        var x = bounds.minX
        var y = bounds.minY
        var rowHeight: CGFloat = 0

        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > bounds.minX, x + size.width > bounds.maxX {
                x = bounds.minX
                y += rowHeight + spacing
                rowHeight = 0
            }

            view.place(
                at: CGPoint(x: x, y: y),
                anchor: .topLeading,
                proposal: ProposedViewSize(width: size.width, height: size.height)
            )
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}
