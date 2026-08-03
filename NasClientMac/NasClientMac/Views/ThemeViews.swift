import SwiftUI

struct ThemeBackground: View {
    let theme: AppTheme

    var body: some View {
        ZStack {
            (theme == .light ? Color.white : Color.black)
            LinearGradient(
                colors: theme == .light
                    ? [
                        Color(red: 0.82, green: 0.94, blue: 1.0).opacity(0.78),
                        Color.white.opacity(0.92),
                        Color(red: 0.82, green: 1.0, blue: 0.90).opacity(0.72)
                    ]
                    : [
                        Color.black,
                        Color(red: 0.15, green: 0.07, blue: 0.25).opacity(0.92),
                        Color(red: 0.02, green: 0.20, blue: 0.13).opacity(0.86)
                    ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            Circle()
                .fill(
                    theme == .light
                        ? Color.cyan.opacity(0.18)
                        : Color.purple.opacity(0.22)
                )
                .frame(width: 520)
                .blur(radius: 80)
                .offset(x: -300, y: -220)
            Circle()
                .fill(
                    theme == .light
                        ? Color.green.opacity(0.16)
                        : Color.green.opacity(0.13)
                )
                .frame(width: 460)
                .blur(radius: 90)
                .offset(x: 360, y: 250)
        }
        .ignoresSafeArea()
        .animation(.easeInOut(duration: 0.48), value: theme)
        .accessibilityHidden(true)
    }
}

struct ThemeToggleButton: View {
    @Bindable var model: AppModel

    var body: some View {
        Button {
            withAnimation(.snappy(duration: 0.45, extraBounce: 0.08)) {
                model.toggleTheme()
            }
        } label: {
            Label(
                model.theme == .light ? "切换至暗色" : "切换至亮色",
                systemImage: model.theme.symbolName
            )
            .labelStyle(.iconOnly)
            .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(.glass)
        .help(model.theme == .light ? "切换至暗色主题" : "切换至亮色主题")
        .accessibilityIdentifier("theme.toggle")
    }
}

struct SecurityBadge: View {
    let insecure: Bool

    var body: some View {
        Label(
            insecure ? "本地 HTTP · 未加密" : "HTTPS 加密",
            systemImage: insecure ? "exclamationmark.shield.fill" : "lock.shield.fill"
        )
        .font(.caption.weight(.semibold))
        .foregroundStyle(insecure ? .orange : .green)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .glassEffect(.regular, in: .capsule)
        .accessibilityIdentifier("connection.security")
    }
}

struct BusyOverlay: View {
    let title: String

    var body: some View {
        HStack(spacing: 10) {
            ProgressView()
                .controlSize(.small)
            Text(title)
                .font(.callout.weight(.medium))
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .glassEffect(.regular, in: .capsule)
        .transition(.move(edge: .bottom).combined(with: .opacity))
    }
}

struct TransferProgressOverlay: View {
    let transfers: [ActiveTransferProgress]

    private var totalRate: Int64 {
        transfers.reduce(0) { $0 + $1.currentBytesPerSecond }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(spacing: 9) {
                ProgressView()
                    .controlSize(.small)
                Image(systemName: transfers.count == 1
                    ? (transfers[0].direction == .upload ? "arrow.up" : "arrow.down")
                    : "arrow.up.arrow.down")
                Text(title)
                    .font(.callout.weight(.semibold))
                    .lineLimit(1)
                Spacer(minLength: 12)
                Text("\(formattedBytes(totalRate))/s")
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
            if transfers.count == 1, let fraction = transfers[0].fraction {
                ProgressView(value: fraction)
                    .progressViewStyle(.linear)
                Text(
                    "\(Int(fraction * 100))% · 已传输 \(formattedBytes(transfers[0].bytesTransferred))" +
                    " · 平均 \(formattedBytes(transfers[0].averageBytesPerSecond))/s"
                )
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
            } else if transfers.count == 1 {
                Text(
                    "已传输 \(formattedBytes(transfers[0].bytesTransferred))" +
                    " · 平均 \(formattedBytes(transfers[0].averageBytesPerSecond))/s"
                )
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
            } else {
                ForEach(Array(transfers.prefix(3))) { transfer in
                    VStack(alignment: .leading, spacing: 3) {
                        HStack {
                            Text(transfer.fileName)
                                .lineLimit(1)
                            Spacer()
                            Text("\(formattedBytes(transfer.currentBytesPerSecond))/s")
                                .monospacedDigit()
                        }
                        if let fraction = transfer.fraction {
                            ProgressView(value: fraction)
                                .progressViewStyle(.linear)
                        }
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
            }
        }
        .frame(width: 430)
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .glassEffect(.regular, in: .rect(cornerRadius: 16))
        .transition(.move(edge: .bottom).combined(with: .opacity))
    }

    private var title: String {
        if transfers.count == 1 {
            let transfer = transfers[0]
            return "正在\(transfer.direction == .upload ? "上传" : "下载") \(transfer.fileName)"
        }
        return "\(transfers.count) 个传输正在进行"
    }

    private func formattedBytes(_ value: Int64) -> String {
        max(0, value).formatted(.byteCount(style: .file))
    }
}
