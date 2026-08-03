import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct FileBrowserView: View {
    enum SidebarSelection: Hashable {
        case files
        case transfers
    }

    @Bindable var model: AppModel
    @State private var sidebarSelection: SidebarSelection? = .files
    @State private var showingCreateFile = false
    @State private var showingCreateDirectory = false
    @State private var showingMove = false
    @State private var showingCopy = false
    @State private var showingDeleteConfirmation = false
    @State private var showingEditor = false
    @State private var showingHexEditor = false
    @State private var showingSettings = false
    @State private var showingEmailChange = false
    @State private var showingLogoutAllConfirmation = false
    @State private var showingDeleteAccount = false
    @State private var showingUploadOptions = false
    @State private var pendingUploadURLs: [URL] = []
    @State private var pendingUploadUnzip = false

    var body: some View {
        NavigationSplitView {
            List(selection: $sidebarSelection) {
                Section("浏览") {
                    Label("所有文件", systemImage: "externaldrive.fill")
                        .tag(SidebarSelection.files)
                    Label("传输记录", systemImage: "arrow.up.arrow.down")
                        .tag(SidebarSelection.transfers)
                }

                Section("连接") {
                    VStack(alignment: .leading, spacing: 7) {
                        Text(model.sessionEmail)
                            .font(.callout.weight(.medium))
                            .lineLimit(1)
                        SecurityBadge(insecure: model.usesUnencryptedHTTP)
                    }
                    .padding(.vertical, 4)
                }
            }
            .navigationTitle("Nas Client")
            .navigationSplitViewColumnWidth(min: 190, ideal: 220, max: 280)
            .safeAreaInset(edge: .bottom) {
                HStack {
                    Button {
                        showingSettings = true
                    } label: {
                        Image(systemName: "gearshape")
                    }
                    .buttonStyle(.glass)
                    .help("服务器设置")

                    Menu {
                        Button("修改邮箱") {
                            showingEmailChange = true
                        }
                        Button("退出登录") {
                            Task { await model.logout() }
                        }
                        Button("退出所有设备", role: .destructive) {
                            showingLogoutAllConfirmation = true
                        }
                        Divider()
                        Button("永久删除账户", role: .destructive) {
                            showingDeleteAccount = true
                        }
                    } label: {
                        Image(systemName: "person.crop.circle")
                    }
                    .menuStyle(.button)
                    .buttonStyle(.glass)
                    .help("账户")
                    Spacer()
                    ThemeToggleButton(model: model)
                }
                .padding(12)
            }
        } detail: {
            switch sidebarSelection {
            case .transfers:
                TransferHistoryView(model: model)
            default:
                browserContent
            }
        }
        .navigationSplitViewStyle(.balanced)
        .sheet(isPresented: $showingCreateFile) {
            CreateItemView(model: model, directory: false)
        }
        .sheet(isPresented: $showingCreateDirectory) {
            CreateItemView(model: model, directory: true)
        }
        .sheet(isPresented: $showingMove) {
            TransferItemView(model: model, copy: false)
        }
        .sheet(isPresented: $showingCopy) {
            TransferItemView(model: model, copy: true)
        }
        .sheet(isPresented: $showingSettings) {
            ServerSettingsView(model: model)
        }
        .sheet(isPresented: $showingEmailChange) {
            ChangeEmailView(model: model)
        }
        .sheet(isPresented: $showingEditor) {
            if let entry = model.selectedEntry {
                TextEditorView(model: model, entry: entry)
            }
        }
        .sheet(isPresented: $showingHexEditor) {
            if let entry = model.selectedEntry, !entry.isDirectory {
                HexEditorView(model: model, entry: entry)
            }
        }
        .sheet(isPresented: $showingDeleteAccount) {
            DeleteAccountView(model: model)
        }
        .sheet(item: $model.preparedPreview, onDismiss: model.closePreview) { preview in
            MediaPreviewView(preview: preview)
        }
        .sheet(isPresented: $showingUploadOptions, onDismiss: {
            pendingUploadURLs = []
        }) {
            UploadOptionsView(
                model: model,
                urls: pendingUploadURLs,
                unzipArchives: pendingUploadUnzip
            )
        }
        .confirmationDialog(
            "确认删除",
            isPresented: $showingDeleteConfirmation,
            titleVisibility: .visible
        ) {
            Button("删除 \(model.selection.count) 个项目", role: .destructive) {
                Task { await model.deleteSelected() }
            }
            Button("取消", role: .cancel) {}
        } message: {
            if model.selection.count > 1 {
                Text("所选文件和文件夹将永久删除；文件夹中的内容也会一并删除。")
            } else if model.selectedEntry?.isDirectory == true {
                Text("文件夹及其中的所有内容将永久删除。")
            } else {
                Text("该文件将从服务器永久删除。")
            }
        }
        .confirmationDialog(
            "退出所有设备",
            isPresented: $showingLogoutAllConfirmation,
            titleVisibility: .visible
        ) {
            Button("退出所有设备", role: .destructive) {
                Task { await model.logoutAll() }
            }
            Button("取消", role: .cancel) {}
        } message: {
            Text("该账户的所有 Access Token 和 Refresh Token 都会失效。")
        }
    }

    private var browserContent: some View {
        VStack(spacing: 0) {
            browserHeader
            Divider()
            if model.isLoadingFiles && model.entries.isEmpty {
                ProgressView("正在载入文件…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if model.visibleEntries.isEmpty {
                ContentUnavailableView(
                    model.searchText.isEmpty ? "此文件夹为空" : "没有匹配的文件",
                    systemImage: model.searchText.isEmpty ? "folder" : "magnifyingglass",
                    description: Text(model.searchText.isEmpty ? "上传文件或创建新项目。" : "请尝试其他关键词。")
                )
            } else {
                fileList
            }
        }
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button {
                    Task { await model.refreshFiles() }
                } label: {
                    Label("刷新", systemImage: "arrow.clockwise")
                }
                .disabled(model.isLoadingFiles)
                .keyboardShortcut("r", modifiers: .command)

                Menu {
                    Button("上传文件…", systemImage: "arrow.up.doc") {
                        chooseUploads(unzip: false)
                    }
                    Button("上传并解压 ZIP…", systemImage: "archivebox") {
                        chooseUploads(unzip: true)
                    }
                } label: {
                    Label("上传", systemImage: "arrow.up.circle")
                }
                .accessibilityIdentifier("files.upload")

                Button {
                    downloadSelection()
                } label: {
                    Label("下载", systemImage: "arrow.down.circle")
                }
                .disabled(model.selection.isEmpty)
                .accessibilityIdentifier("files.download")

                Button {
                    model.selectAllVisible()
                } label: {
                    Label("全选", systemImage: "checkmark.circle")
                }
                .disabled(model.visibleEntries.isEmpty)
                .keyboardShortcut("a", modifiers: .command)

                Menu {
                    Button("新建文件夹", systemImage: "folder.badge.plus") {
                        showingCreateDirectory = true
                    }
                    Button("新建文件", systemImage: "doc.badge.plus") {
                        showingCreateFile = true
                    }
                } label: {
                    Label("新建", systemImage: "plus")
                }
            }
        }
    }

    private var browserHeader: some View {
        VStack(spacing: 10) {
            HStack(spacing: 8) {
                Button {
                    Task { await model.navigate(to: RemotePath.parent(of: model.currentPath)) }
                } label: {
                    Image(systemName: "chevron.left")
                }
                .buttonStyle(.glass)
                .disabled(model.currentPath.isEmpty)
                .help("上一级")

                Button {
                    Task { await model.navigate(to: "") }
                } label: {
                    Image(systemName: "house.fill")
                }
                .buttonStyle(.glass)
                .help("根目录")

                breadcrumb

                Spacer(minLength: 12)

                TextField("搜索", text: $model.searchText)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 220)
                    .accessibilityIdentifier("files.search")

                Menu {
                    Picker("排序方式", selection: $model.sort) {
                        ForEach(BrowserSort.allCases, id: \.self) { sort in
                            Text(sort.title).tag(sort)
                        }
                    }
                    Divider()
                    Button(model.ascending ? "降序" : "升序") {
                        model.ascending.toggle()
                    }
                } label: {
                    Image(systemName: "arrow.up.arrow.down")
                }
                .menuStyle(.button)
                .buttonStyle(.glass)
            }

            HStack {
                Text("名称")
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text("大小")
                    .frame(width: 110, alignment: .trailing)
                Text("修改时间")
                    .frame(width: 160, alignment: .trailing)
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 52)
        }
        .padding(.horizontal, 14)
        .padding(.top, 12)
        .padding(.bottom, 8)
    }

    private var breadcrumb: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 4) {
                Text(model.currentPath.isEmpty ? "根目录" : "/")
                    .foregroundStyle(.secondary)
                ForEach(RemotePath.components(of: model.currentPath), id: \.path) { component in
                    Button(component.name) {
                        Task { await model.navigate(to: component.path) }
                    }
                    .buttonStyle(.plain)
                    Image(systemName: "chevron.right")
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                }
            }
            .font(.callout)
        }
        .scrollIndicators(.hidden)
        .frame(maxWidth: 430)
    }

    private var fileList: some View {
        List {
            ForEach(model.visibleEntries) { entry in
                FileRowView(
                    entry: entry,
                    selected: model.selection.contains(entry.id)
                )
                    .onTapGesture {
                        handlePrimaryClick(on: entry)
                    }
                    .contextMenu {
                        if entry.isDirectory {
                            Button("打开") {
                                Task { await model.open(entry) }
                            }
                        }
                        Button("下载…") {
                            selectForContextAction(entry)
                            downloadSelection()
                        }
                        if !entry.isDirectory {
                            if entry.canPreviewMedia {
                                Button("预览", systemImage: "play.rectangle") {
                                    model.selection = [entry.id]
                                    Task { await model.preparePreview(for: entry) }
                                }
                            }
                            Button(entry.isLikelyEditableText ? "编辑文本" : "尝试作为文本打开") {
                                model.selection = [entry.id]
                                showingEditor = true
                            }
                            Button("十六进制预览与编辑", systemImage: "number") {
                                model.selection = [entry.id]
                                showingHexEditor = true
                            }
                        }
                        Divider()
                        Button(model.selection.count > 1 ? "移动所选项目…" : "移动或重命名…") {
                            selectForContextAction(entry)
                            showingMove = true
                        }
                        Button(model.selection.count > 1 ? "复制所选项目…" : "复制…") {
                            selectForContextAction(entry)
                            showingCopy = true
                        }
                        Divider()
                        Button("删除", role: .destructive) {
                            selectForContextAction(entry)
                            showingDeleteConfirmation = true
                        }
                    }
                    .listRowBackground(
                        model.selection.contains(entry.id)
                            ? Color(nsColor: .systemBlue)
                            : Color.clear
                    )
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .safeAreaInset(edge: .bottom) {
            if !model.selection.isEmpty {
                selectionActions
            }
        }
    }

    private var selectionActions: some View {
        GlassEffectContainer(spacing: 12) {
            HStack(spacing: 8) {
                Text("已选择 \(model.selection.count) 项")
                    .font(.callout.weight(.medium))
                    .padding(.horizontal, 6)
                if model.selectedEntry?.isLikelyEditableText == true {
                    Button("编辑", systemImage: "square.and.pencil") {
                        showingEditor = true
                    }
                    .buttonStyle(.glass)
                }
                if model.selectedEntry?.isDirectory == false {
                    Button("十六进制", systemImage: "number") {
                        showingHexEditor = true
                    }
                    .buttonStyle(.glass)
                }
                if let entry = model.selectedEntry, entry.canPreviewMedia {
                    Button("预览", systemImage: "play.rectangle") {
                        Task { await model.preparePreview(for: entry) }
                    }
                    .buttonStyle(.glass)
                    .disabled(model.isPreparingPreview)
                }
                Button("移动", systemImage: "arrow.right") {
                    showingMove = true
                }
                .buttonStyle(.glass)
                .accessibilityIdentifier("selection.move")
                Button("复制", systemImage: "doc.on.doc") {
                    showingCopy = true
                }
                .buttonStyle(.glass)
                Button("删除", systemImage: "trash", role: .destructive) {
                    showingDeleteConfirmation = true
                }
                .buttonStyle(.glass)
                Button("取消选择", systemImage: "xmark") {
                    model.clearSelection()
                }
                .buttonStyle(.glass)
            }
        }
        .padding(12)
    }

    private func handlePrimaryClick(on entry: RemoteFileEntry) {
        let event = NSApp.currentEvent
        model.select(
            entry,
            modifierFlags: event?.modifierFlags ?? NSEvent.modifierFlags
        )

        guard let event else { return }
        switch event.type {
        case .leftMouseDown, .leftMouseUp:
            guard event.clickCount == 2 else { return }
        default:
            return
        }

        if entry.isDirectory {
            Task { await model.open(entry) }
        } else if entry.canPreviewMedia {
            Task { await model.preparePreview(for: entry) }
        } else if entry.isLikelyEditableText {
            showingEditor = true
        }
    }

    private func chooseUploads(unzip: Bool) {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = !unzip
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        panel.resolvesAliases = true
        // An empty list is AppKit's documented "allow every file type" value.  Using
        // abstract UTTypes such as `.data` and `.content` excludes valid formats on
        // some systems (notably HEIC files supplied by Photos/Finder providers).
        panel.allowedContentTypes = unzip ? [.zip] : []
        panel.message = unzip ? "选择要在当前目录中安全解压的 ZIP 文件" : "选择要上传到当前目录的文件"
        guard panel.runModal() == .OK else { return }
        pendingUploadURLs = panel.urls
        pendingUploadUnzip = unzip
        showingUploadOptions = true
    }

    private func downloadSelection() {
        let selected = model.selectedEntries
        guard !selected.isEmpty else { return }
        if selected.count == 1, let entry = selected.first {
            let panel = NSSavePanel()
            panel.nameFieldStringValue = entry.isDirectory ? "\(entry.name).zip" : entry.name
            panel.canCreateDirectories = true
            panel.message = entry.isDirectory ? "文件夹将下载为 ZIP 压缩包" : "选择保存位置"
            guard panel.runModal() == .OK, let destination = panel.url else { return }
            Task {
                await model.downloadSelected(to: destination, destinationIsDirectory: false)
            }
            return
        }

        let names = selected.map { $0.isDirectory ? "\($0.name).zip" : $0.name }
        guard Set(names).count == names.count else {
            model.show(BatchDownloadError.duplicateNames)
            return
        }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.canCreateDirectories = true
        panel.prompt = "选择"
        panel.message = "选择保存 \(selected.count) 个项目的文件夹；文件夹会保存为 ZIP。"
        guard panel.runModal() == .OK, let destination = panel.url else { return }

        let existing = names.filter {
            FileManager.default.fileExists(
                atPath: destination.appending(component: $0).path
            )
        }
        if !existing.isEmpty {
            let alert = NSAlert()
            alert.messageText = "目标中已有 \(existing.count) 个同名项目"
            alert.informativeText = "继续将原子覆盖这些文件，其余文件不受影响。"
            alert.alertStyle = .warning
            alert.addButton(withTitle: "继续")
            alert.addButton(withTitle: "取消")
            guard alert.runModal() == .alertFirstButtonReturn else { return }
        }
        Task {
            await model.downloadSelected(to: destination, destinationIsDirectory: true)
        }
    }

    private func selectForContextAction(_ entry: RemoteFileEntry) {
        if !model.selection.contains(entry.id) {
            model.selection = [entry.id]
        }
    }
}

private enum BatchDownloadError: LocalizedError {
    case duplicateNames

    var errorDescription: String? {
        "所选文件夹生成的 ZIP 名称与另一个所选文件重名，请分开下载。"
    }
}
