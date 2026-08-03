import Foundation
import SwiftUI

/// 以 4 KiB 固定分页打开任意大小文件。保存是等长覆盖，并由服务端用原分页
/// SHA-256 做乐观并发校验，避免另一客户端的修改被静默覆盖。
struct HexEditorView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    let entry: RemoteFileEntry

    @State private var offset: UInt64 = 0
    @State private var chunk: BinaryChunkResponse?
    @State private var hexText = ""
    @State private var originalHex = ""
    @State private var loading = true
    @State private var saving = false
    @State private var message: String?

    private var parsedData: Data? { Self.parseHex(hexText) }
    private var hasChanges: Bool { hexText != originalHex }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Label(entry.name, systemImage: "number")
                    .font(.headline)
                Text("偏移 0x\(String(offset, radix: 16).uppercased())")
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                Spacer()
                if hasChanges {
                    Text("未保存")
                        .font(.caption)
                        .foregroundStyle(.orange)
                }
                Button("还原") { hexText = originalHex }
                    .disabled(saving || !hasChanges)
                Button("关闭") { dismiss() }
                    .disabled(saving || hasChanges)
                Button(saving ? "保存中…" : "保存") { save() }
                    .buttonStyle(.glassProminent)
                    .disabled(!canSave)
                    .keyboardShortcut("s", modifiers: .command)
            }
            .padding(14)

            Divider()

            if loading {
                ProgressView("正在读取二进制分页…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let chunk, chunk.dataBase64.isEmpty {
                ContentUnavailableView(
                    "空文件",
                    systemImage: "doc",
                    description: Text("文件中没有可预览或编辑的字节。")
                )
            } else if let chunk {
                editor(chunk: chunk)
            } else {
                ContentUnavailableView(
                    "无法打开分页",
                    systemImage: "exclamationmark.triangle",
                    description: Text(message ?? "服务器没有返回二进制数据。")
                )
            }

            Divider()
            HStack {
                Button("上一页", systemImage: "chevron.left") {
                    offset = offset >= Self.pageBytes ? offset - Self.pageBytes : 0
                }
                .disabled(loading || saving || offset == 0 || hasChanges)

                Button("下一页", systemImage: "chevron.right") {
                    offset += Self.pageBytes
                }
                .disabled(
                    loading || saving || hasChanges || chunk.map {
                        offset + UInt64($0.dataBase64.count) >= $0.fileSize
                    } != false
                )

                Spacer()
                if let chunk {
                    Text("\(chunk.dataBase64.count) 字节 / 文件 \(chunk.fileSize) 字节")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
            .padding(14)
        }
        .frame(minWidth: 820, minHeight: 600)
        .task(id: offset) { await loadPage() }
        .interactiveDismissDisabled(hasChanges || saving)
    }

    @ViewBuilder
    private func editor(chunk: BinaryChunkResponse) -> some View {
        HSplitView {
            VStack(alignment: .leading, spacing: 6) {
                Text("十六进制字节（仅允许等长覆盖）")
                    .font(.caption.weight(.medium))
                TextEditor(text: $hexText)
                    .font(.system(.body, design: .monospaced))
                    .onChange(of: hexText) { _, value in
                        let filtered = value.filter { $0.isWhitespace || $0.isHexDigit }
                        if filtered != value {
                            hexText = String(filtered.prefix(Self.maxHexCharacters))
                        } else if value.count > Self.maxHexCharacters {
                            hexText = String(value.prefix(Self.maxHexCharacters))
                        }
                        message = nil
                    }
                    .accessibilityIdentifier("hexEditor.content")
                Text(validationText(for: chunk))
                    .font(.caption)
                    .foregroundColor(canSave || !hasChanges ? .secondary : .red)
            }
            .padding(12)

            VStack(alignment: .leading, spacing: 6) {
                Text("ASCII 预览")
                    .font(.caption.weight(.medium))
                ScrollView([.horizontal, .vertical]) {
                    Text(Self.asciiDump(parsedData ?? chunk.dataBase64, offset: offset))
                        .font(.system(.body, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .topLeading)
                }
                if let message {
                    Text(message)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            .padding(12)
            .frame(minWidth: 280)
        }
    }

    private var canSave: Bool {
        guard !loading, !saving, hasChanges, let chunk, let parsedData else { return false }
        return !parsedData.isEmpty && parsedData.count == chunk.dataBase64.count
    }

    private func validationText(for chunk: BinaryChunkResponse) -> String {
        guard let parsedData else { return "存在不完整的十六进制字节" }
        return "\(parsedData.count)/\(chunk.dataBase64.count) 字节"
    }

    private func loadPage() async {
        loading = true
        message = nil
        defer { loading = false }
        do {
            let loaded = try await model.loadBinaryChunk(path: entry.path, offset: offset)
            chunk = loaded
            let formatted = Self.editableHex(loaded.dataBase64)
            hexText = formatted
            originalHex = formatted
        } catch {
            chunk = nil
            message = error.localizedDescription
        }
    }

    private func save() {
        guard let chunk, let parsedData, parsedData.count == chunk.dataBase64.count else { return }
        saving = true
        Task {
            defer { saving = false }
            do {
                let saved = try await model.saveBinaryChunk(chunk, data: parsedData)
                self.chunk = saved
                let formatted = Self.editableHex(saved.dataBase64)
                hexText = formatted
                originalHex = formatted
            } catch {
                message = error.localizedDescription
            }
        }
    }

    private static func editableHex(_ data: Data) -> String {
        data.enumerated().reduce(into: "") { result, item in
            if item.offset > 0 {
                result.append(item.offset.isMultiple(of: bytesPerRow) ? "\n" : " ")
            }
            result.append(String(format: "%02X", item.element))
        }
    }

    private static func parseHex(_ value: String) -> Data? {
        let compact = value.filter { !$0.isWhitespace }
        guard compact.count.isMultiple(of: 2), compact.allSatisfy(\.isHexDigit) else {
            return nil
        }
        var output = Data(capacity: compact.count / 2)
        var index = compact.startIndex
        while index < compact.endIndex {
            let next = compact.index(index, offsetBy: 2)
            guard let byte = UInt8(compact[index..<next], radix: 16) else { return nil }
            output.append(byte)
            index = next
        }
        return output
    }

    private static func asciiDump(_ data: Data, offset: UInt64) -> String {
        let bytes = [UInt8](data)
        return stride(from: 0, to: bytes.count, by: bytesPerRow).map { rowStart in
            let row = bytes[rowStart..<min(rowStart + bytesPerRow, bytes.count)]
            let text = row.map { byte in
                byte >= 0x20 && byte <= 0x7e ? String(UnicodeScalar(byte)) : "."
            }.joined()
            return String(format: "%08llX  %@", offset + UInt64(rowStart), text)
        }.joined(separator: "\n")
    }

    private static let pageBytes: UInt64 = 4_096
    private static let bytesPerRow = 16
    private static let maxHexCharacters = 16_384
}

private extension Character {
    var isHexDigit: Bool {
        isNumber || ("a"..."f").contains(lowercased())
    }
}
