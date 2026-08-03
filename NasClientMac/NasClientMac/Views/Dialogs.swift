import SwiftUI

struct CreateItemView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    let directory: Bool
    @State private var name = ""
    @State private var busy = false
    @State private var message: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Label(
                directory ? "新建文件夹" : "新建文件",
                systemImage: directory ? "folder.badge.plus" : "doc.badge.plus"
            )
            .font(.title2.bold())
            TextField(directory ? "文件夹名称" : "文件名称", text: $name)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("create.name")
            if let message {
                Text(message)
                    .foregroundStyle(.red)
                    .font(.callout)
            }
            HStack {
                Spacer()
                Button("取消", role: .cancel) { dismiss() }
                Button("创建") {
                    busy = true
                    Task {
                        do {
                            try await model.create(name: name, directory: directory)
                            dismiss()
                        } catch {
                            message = error.localizedDescription
                        }
                        busy = false
                    }
                }
                .buttonStyle(.glassProminent)
                .disabled(name.isEmpty || busy)
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier("create.submit")
            }
        }
        .padding(26)
        .frame(width: 420)
    }
}

struct TransferItemView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    let copy: Bool
    @State private var destination: String
    @State private var overwrite = false
    @State private var busy = false
    @State private var message: String?

    init(model: AppModel, copy: Bool) {
        self.model = model
        self.copy = copy
        let selected = model.selectedEntry
        _destination = State(
            initialValue: selected.map {
                RemotePath.join(RemotePath.parent(of: $0.path), $0.name)
            } ?? model.currentPath
        )
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Label(
                copy ? "复制项目" : (model.selection.count > 1 ? "移动项目" : "移动或重命名"),
                systemImage: copy ? "doc.on.doc" : "arrow.right"
            )
                .font(.title2.bold())
            Text(
                model.selection.count > 1
                    ? "请输入目标文件夹相对路径；各项目保留原名称，留空表示根目录。"
                    : "请输入完整的目标相对路径"
            )
                .foregroundStyle(.secondary)
            TextField(
                model.selection.count > 1 ? "目标文件夹" : "folder/name.ext",
                text: $destination
            )
                .textFieldStyle(.roundedBorder)
                .font(.body.monospaced())
                .accessibilityIdentifier("transfer.destination")
            Toggle("覆盖已存在的文件", isOn: $overwrite)
            if let message {
                Text(message)
                    .foregroundStyle(.red)
                    .font(.callout)
            }
            HStack {
                Spacer()
                Button("取消", role: .cancel) { dismiss() }
                Button(copy ? "复制" : "移动") {
                    busy = true
                    Task {
                        do {
                            try await model.transferSelected(
                                destination: destination,
                                copy: copy,
                                overwrite: overwrite
                            )
                            dismiss()
                        } catch {
                            message = error.localizedDescription
                        }
                        busy = false
                    }
                }
                .buttonStyle(.glassProminent)
                .disabled((destination.isEmpty && model.selection.count == 1) || busy)
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(26)
        .frame(width: 480)
    }
}

struct TextEditorView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    let entry: RemoteFileEntry
    @State private var content = ""
    @State private var originalContent = ""
    @State private var loading = true
    @State private var saving = false
    @State private var message: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Image(systemName: "doc.text")
                Text(entry.name)
                    .font(.headline)
                Spacer()
                if content != originalContent {
                    Text("未保存")
                        .font(.caption)
                        .foregroundStyle(.orange)
                }
                Button("关闭") { dismiss() }
                Button("保存") { save() }
                    .buttonStyle(.glassProminent)
                    .disabled(loading || saving || content == originalContent)
                    .keyboardShortcut("s", modifiers: .command)
                    .accessibilityIdentifier("editor.save")
            }
            .padding(14)

            Divider()

            if loading {
                ProgressView("正在安全读取 UTF-8 文本…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let message {
                ContentUnavailableView(
                    "无法打开",
                    systemImage: "exclamationmark.triangle",
                    description: Text(message)
                )
            } else {
                TextEditor(text: $content)
                    .font(.system(.body, design: .monospaced))
                    .scrollContentBackground(.hidden)
                    .padding(12)
                    .accessibilityIdentifier("editor.content")
            }
        }
        .frame(minWidth: 720, minHeight: 520)
        .task {
            do {
                let response = try await model.loadText(for: entry)
                content = response.content
                originalContent = response.content
            } catch {
                message = error.localizedDescription
            }
            loading = false
        }
        .interactiveDismissDisabled(content != originalContent)
    }

    private func save() {
        saving = true
        Task {
            do {
                try await model.saveText(path: entry.path, content: content)
                originalContent = content
            } catch {
                message = error.localizedDescription
            }
            saving = false
        }
    }
}

struct UploadOptionsView: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var model: AppModel
    let urls: [URL]
    let unzipArchives: Bool
    @State private var overwrite = false

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Label(
                unzipArchives ? "上传并解压" : "上传文件",
                systemImage: unzipArchives ? "archivebox" : "arrow.up.doc"
            )
            .font(.title2.bold())

            Text(urls.count == 1 ? urls[0].lastPathComponent : "已选择 \(urls.count) 个文件")
                .lineLimit(2)
                .truncationMode(.middle)

            Toggle(
                unzipArchives ? "覆盖压缩包中已存在的文件" : "覆盖服务器上的同名文件",
                isOn: $overwrite
            )

            if unzipArchives {
                Label("服务端会校验路径穿越、符号链接、条目数、解压总量和异常压缩比。", systemImage: "checkmark.shield")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            HStack {
                Spacer()
                Button("取消", role: .cancel) { dismiss() }
                Button("开始上传") {
                    let selectedURLs = urls
                    let shouldUnzip = unzipArchives
                    let shouldOverwrite = overwrite
                    dismiss()
                    Task {
                        await model.upload(
                            urls: selectedURLs,
                            unzipArchives: shouldUnzip,
                            overwrite: shouldOverwrite
                        )
                    }
                }
                .buttonStyle(.glassProminent)
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier("upload.confirm")
            }
        }
        .padding(26)
        .frame(width: 480)
    }
}
