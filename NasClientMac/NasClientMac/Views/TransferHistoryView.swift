import SwiftData
import SwiftUI

struct TransferHistoryView: View {
    @Environment(\.modelContext) private var modelContext
    @Bindable var model: AppModel
    @Query(sort: \TransferRecord.completedAt, order: .reverse)
    private var records: [TransferRecord]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("传输记录")
                    .font(.title2.bold())
                Spacer()
                if !records.isEmpty {
                    Button("清除记录", role: .destructive) {
                        withAnimation {
                            records.forEach(modelContext.delete)
                            try? modelContext.save()
                        }
                    }
                    .buttonStyle(.glass)
                }
            }
            .padding(.horizontal, 18)
            .padding(.top, 18)

            if records.isEmpty && model.activeTransferProgresses.isEmpty {
                ContentUnavailableView(
                    "暂无传输",
                    systemImage: "arrow.up.arrow.down",
                    description: Text("完成的上传和下载会显示在这里。")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    if !model.activeTransferProgresses.isEmpty {
                        Section("正在进行") {
                            ForEach(model.activeTransferProgresses) { transfer in
                                ActiveTransferRow(transfer: transfer)
                            }
                        }
                    }
                    if !records.isEmpty {
                        Section("已完成") {
                            ForEach(records) { record in
                                HStack(spacing: 12) {
                                    Image(systemName: record.direction == .upload ? "arrow.up.circle.fill" : "arrow.down.circle.fill")
                                        .foregroundStyle(record.succeeded ? .green : .red)
                                    VStack(alignment: .leading, spacing: 3) {
                                        Text(record.fileName).lineLimit(1)
                                        Text(record.remotePath)
                                            .font(.caption.monospaced())
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    }
                                    Spacer()
                                    Text(record.byteCount.formatted(.byteCount(style: .file)))
                                        .foregroundStyle(.secondary)
                                    Text(record.completedAt, format: .dateTime.month().day().hour().minute())
                                        .foregroundStyle(.secondary)
                                        .frame(width: 110, alignment: .trailing)
                                }
                                .padding(.vertical, 5)
                            }
                        }
                    }
                }
                .scrollContentBackground(.hidden)
            }
        }
    }
}

private struct ActiveTransferRow: View {
    let transfer: ActiveTransferProgress

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: transfer.direction == .upload
                ? "arrow.up.circle.fill" : "arrow.down.circle.fill")
                .foregroundStyle(.blue)
            VStack(alignment: .leading, spacing: 5) {
                Text(transfer.fileName).lineLimit(1)
                if let fraction = transfer.fraction {
                    ProgressView(value: fraction)
                    Text("\(Int(fraction * 100))% · \(format(transfer.bytesTransferred))")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                } else {
                    Text("已传输 \(format(transfer.bytesTransferred))")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
            Spacer()
            VStack(alignment: .trailing, spacing: 3) {
                Text("\(format(transfer.currentBytesPerSecond))/s")
                    .monospacedDigit()
                Text("平均 \(format(transfer.averageBytesPerSecond))/s")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 5)
    }

    private func format(_ value: Int64) -> String {
        max(0, value).formatted(.byteCount(style: .file))
    }
}
