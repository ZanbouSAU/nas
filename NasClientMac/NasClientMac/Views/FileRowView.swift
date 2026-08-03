import SwiftUI

struct FileRowView: View {
    let entry: RemoteFileEntry
    let selected: Bool

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: entry.systemImage)
                .font(.title3)
                .symbolRenderingMode(.hierarchical)
                .foregroundStyle(iconColor)
                .frame(width: 28)
            Text(entry.name)
                .lineLimit(1)
                .truncationMode(.middle)
                .foregroundStyle(primaryColor)
                .frame(maxWidth: .infinity, alignment: .leading)
            Text(entry.isDirectory ? "—" : entry.size.formatted(.byteCount(style: .file)))
                .font(.callout.monospacedDigit())
                .foregroundStyle(secondaryColor)
                .frame(width: 110, alignment: .trailing)
            Text(entry.modifiedAtUtc, format: .dateTime.year().month().day().hour().minute())
                .font(.callout)
                .foregroundStyle(secondaryColor)
                .frame(width: 160, alignment: .trailing)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(
            "\(entry.isDirectory ? "文件夹" : "文件") \(entry.name)"
        )
        .accessibilityValue(selected ? "已选择" : "未选择")
        .accessibilityIdentifier("file.row.\(entry.id)")
    }

    private var iconColor: Color {
        if selected {
            return .white
        }
        return entry.isDirectory ? .blue : .secondary
    }

    private var primaryColor: Color {
        selected ? .white : .primary
    }

    private var secondaryColor: Color {
        selected ? .white.opacity(0.82) : .secondary
    }
}
