import AppKit
import Foundation
import Observation
import SwiftData

@MainActor
@Observable
/// macOS 客户端的单一界面状态源和业务编排边界。
///
/// 网络与凭据细节交给 `APIClient`；本类型只在主 Actor 上更新 SwiftUI/SwiftData
/// 状态。上传可并发执行，而文件列表刷新通过状态检查避免旧结果覆盖新目录。
final class AppModel {
    private static let maxConcurrentTransfers = 3
    private static let maxPreviewBytes: UInt64 = 8 * 1_024 * 1_024 * 1_024
    private static let previewSpaceReserve: Int64 = 128 * 1_024 * 1_024

    private struct DownloadJob: Sendable {
        let entry: RemoteFileEntry
        let destination: URL
    }

    enum LaunchState: Equatable {
        case loading
        case signedOut
        case signedIn
    }

    private(set) var launchState: LaunchState = .loading
    private(set) var sessionEmail = ""
    private(set) var entries: [RemoteFileEntry] = []
    private(set) var currentPath = ""
    private(set) var isLoadingFiles = false
    private(set) var activeTransferProgress: [UUID: ActiveTransferProgress] = [:]
    var preparedPreview: PreparedMediaPreview?
    private(set) var isPreparingPreview = false
    var selection: Set<String> = []
    var searchText = ""
    var sort: BrowserSort = .name
    var ascending = true
    var alertMessage: String?
    var transientMessage: String?
    var theme: AppTheme = .light
    var serverAddressText = "http://127.0.0.1:6182"
    private(set) var usesUnencryptedHTTP = true

    private var preference: AppPreference?
    private var modelContext: ModelContext?
    private var client: APIClient
    private var transientTask: Task<Void, Never>?
    private var selectionAnchor: String?
    private var transferRateEstimators: [UUID: TransferRateEstimator] = [:]

    init() {
        guard let address = try? ServerAddress("http://127.0.0.1:6182") else {
            preconditionFailure("内置服务器地址必须有效")
        }
        client = APIClient(address: address, keychain: KeychainStore())
    }

    var visibleEntries: [RemoteFileEntry] {
        let filtered: [RemoteFileEntry]
        if searchText.isEmpty {
            filtered = entries
        } else {
            filtered = entries.filter {
                $0.name.localizedStandardContains(searchText)
            }
        }
        return filtered.sorted { left, right in
            if left.isDirectory != right.isDirectory {
                return left.isDirectory
            }
            let comparison: ComparisonResult
            switch sort {
            case .name:
                comparison = left.name.localizedStandardCompare(right.name)
            case .modified:
                comparison = left.modifiedAtUtc.compare(right.modifiedAtUtc)
            case .size:
                comparison = left.size == right.size
                    ? left.name.localizedStandardCompare(right.name)
                    : (left.size < right.size ? .orderedAscending : .orderedDescending)
            }
            return ascending ? comparison == .orderedAscending : comparison == .orderedDescending
        }
    }

    var selectedEntry: RemoteFileEntry? {
        guard selection.count == 1, let selected = selection.first else { return nil }
        return entries.first { $0.id == selected }
    }

    /// 按当前可见排序返回选择项，避免 `Set` 的非确定顺序影响批量操作与提示。
    var selectedEntries: [RemoteFileEntry] {
        let visible = visibleEntries.filter { selection.contains($0.id) }
        let visibleIDs = Set(visible.map(\.id))
        return visible + entries.filter {
            selection.contains($0.id) && !visibleIDs.contains($0.id)
        }
    }

    var activeTransfers: Int { activeTransferProgress.count }

    var activeTransferProgresses: [ActiveTransferProgress] {
        activeTransferProgress.values.sorted {
            if $0.direction != $1.direction { return $0.direction == .upload }
            return $0.fileName.localizedStandardCompare($1.fileName) == .orderedAscending
        }
    }

    func bootstrap(modelContext: ModelContext) async {
        guard self.modelContext == nil else { return }
        self.modelContext = modelContext
#if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-ui-testing-files") {
            launchState = .signedIn
            sessionEmail = "ui-test@example.com"
            entries = [
                RemoteFileEntry(
                    name: "main.c",
                    path: "main.c",
                    isDirectory: false,
                    size: 81,
                    modifiedAtUtc: Date(timeIntervalSince1970: 1_785_390_000)
                ),
                RemoteFileEntry(
                    name: "Screenshots",
                    path: "Screenshots",
                    isDirectory: true,
                    size: 0,
                    modifiedAtUtc: Date(timeIntervalSince1970: 1_785_389_000)
                )
            ]
            return
        }
        if ProcessInfo.processInfo.arguments.contains("-ui-testing") {
            launchState = .signedOut
            return
        }
#endif
        do {
            let descriptor = FetchDescriptor<AppPreference>()
            let stored = try modelContext.fetch(descriptor).first
            let preference = stored ?? AppPreference()
            if stored == nil {
                modelContext.insert(preference)
                try modelContext.save()
            }
            self.preference = preference
            theme = AppTheme(rawValue: preference.themeValue) ?? .light
            serverAddressText = preference.serverAddress
            let address = try ServerAddress(preference.serverAddress)
            usesUnencryptedHTTP = address.usesUnencryptedHTTP
            await client.configure(address: address)
            if let session = try await client.restoreSession() {
                sessionEmail = session.email
                launchState = .signedIn
                currentPath = preference.lastRemotePath
                await refreshFiles()
            } else {
                launchState = .signedOut
            }
        } catch {
            launchState = .signedOut
            show(error)
        }
    }

    func toggleTheme() {
        theme = theme == .light ? .dark : .light
        preference?.themeValue = theme.rawValue
        saveContext()
    }

    func applyServerAddress(_ rawValue: String) async throws {
        let address = try ServerAddress(rawValue)
        await client.configure(address: address)
        serverAddressText = address.displayValue
        usesUnencryptedHTTP = address.usesUnencryptedHTTP
        preference?.serverAddress = address.displayValue
        preference?.lastRemotePath = ""
        currentPath = ""
        selection.removeAll()
        selectionAnchor = nil
        entries.removeAll()
        sessionEmail = ""
        saveContext()
        if let session = try await client.restoreSession() {
            sessionEmail = session.email
            launchState = .signedIn
            await refreshFiles()
        } else {
            launchState = .signedOut
        }
    }

    func beginLogin(email: String, password: String) async -> ChallengeResponse? {
        do {
            return try await client.beginLogin(
                email: email.trimmingCharacters(in: .whitespacesAndNewlines),
                password: password
            )
        } catch {
            show(error)
            return nil
        }
    }

    func verifyLogin(challengeId: UUID, code: String) async -> Bool {
        do {
            let session = try await client.verifyLogin(
                challengeId: challengeId,
                verificationCode: code
            )
            finishAuthentication(session)
            await refreshFiles()
            return true
        } catch {
            show(error)
            return false
        }
    }

    func requestRegistrationCode(email: String) async -> ChallengeResponse? {
        do {
            return try await client.requestRegistrationCode(
                email: email.trimmingCharacters(in: .whitespacesAndNewlines)
            )
        } catch {
            show(error)
            return nil
        }
    }

    func register(
        email: String,
        password: String,
        confirmation: String,
        fullName: String,
        challengeId: UUID,
        code: String
    ) async -> Bool {
        do {
            let session = try await client.register(
                email: email.trimmingCharacters(in: .whitespacesAndNewlines),
                password: password,
                confirmPassword: confirmation,
                fullName: fullName.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty,
                challengeId: challengeId,
                verificationCode: code
            )
            finishAuthentication(session)
            await refreshFiles()
            return true
        } catch {
            show(error)
            return false
        }
    }

    func requestPasswordResetCode(email: String) async -> ChallengeResponse? {
        do {
            return try await client.requestPasswordResetCode(
                email: email.trimmingCharacters(in: .whitespacesAndNewlines)
            )
        } catch {
            show(error)
            return nil
        }
    }

    func resetPassword(
        challengeId: UUID,
        code: String,
        password: String,
        confirmation: String
    ) async -> Bool {
        do {
            let response = try await client.resetPassword(
                challengeId: challengeId,
                verificationCode: code,
                newPassword: password,
                confirmPassword: confirmation
            )
            notify(response.message)
            return true
        } catch {
            show(error)
            return false
        }
    }

    func requestEmailChange(
        newEmail: String,
        currentPassword: String
    ) async -> ChallengeResponse? {
        do {
            return try await client.requestEmailChange(
                newEmail: newEmail.trimmingCharacters(in: .whitespacesAndNewlines),
                currentPassword: currentPassword
            )
        } catch {
            show(error)
            return nil
        }
    }

    func changeEmail(challengeId: UUID, code: String) async -> Bool {
        do {
            let session = try await client.changeEmail(
                challengeId: challengeId,
                verificationCode: code
            )
            finishAuthentication(session)
            notify("邮箱修改成功，其他设备已退出登录")
            return true
        } catch {
            show(error)
            return false
        }
    }

    func logout() async {
        await client.logout()
        clearSession()
    }

    func logoutAll() async {
        do {
            try await client.logoutAll()
            clearSession()
        } catch {
            show(error)
        }
    }

    func deleteAccount(currentPassword: String) async -> Bool {
        do {
            let response = try await client.deleteAccount(currentPassword: currentPassword)
            clearSession()
            notify(response.message)
            return true
        } catch {
            show(error)
            return false
        }
    }

    func refreshFiles() async {
        guard launchState == .signedIn, !isLoadingFiles else { return }
        isLoadingFiles = true
        defer { isLoadingFiles = false }
        do {
            let response = try await client.list(path: currentPath)
            currentPath = response.path
            entries = response.entries
            let entryIDs = Set(entries.map(\.id))
            selection.formIntersection(entryIDs)
            if selectionAnchor.map({ !entryIDs.contains($0) }) == true {
                selectionAnchor = nil
            }
            preference?.lastRemotePath = response.path
            saveContext()
        } catch {
            handleSessionError(error)
        }
    }

    func navigate(to path: String) async {
        currentPath = path
        selection.removeAll()
        selectionAnchor = nil
        await refreshFiles()
    }

    func select(_ entry: RemoteFileEntry, modifierFlags: NSEvent.ModifierFlags) {
        let flags = modifierFlags.intersection(.deviceIndependentFlagsMask)
        let usesCommand = flags.contains(.command)
        let usesShift = flags.contains(.shift)

        if usesShift,
           let anchor = selectionAnchor,
           let anchorIndex = visibleEntries.firstIndex(where: { $0.id == anchor }),
           let entryIndex = visibleEntries.firstIndex(where: { $0.id == entry.id }) {
            let bounds = min(anchorIndex, entryIndex)...max(anchorIndex, entryIndex)
            let rangeSelection = Set(bounds.map { visibleEntries[$0].id })
            selection = usesCommand ? selection.union(rangeSelection) : rangeSelection
            return
        }

        if usesCommand {
            if selection.contains(entry.id) {
                selection.remove(entry.id)
            } else {
                selection.insert(entry.id)
            }
        } else {
            selection = [entry.id]
        }
        selectionAnchor = entry.id
    }

    func selectAllVisible() {
        selection.formUnion(visibleEntries.map(\.id))
        selectionAnchor = visibleEntries.last?.id
    }

    func clearSelection() {
        selection.removeAll()
        selectionAnchor = nil
    }

    func open(_ entry: RemoteFileEntry) async {
        guard entry.isDirectory else {
            selection = [entry.id]
            return
        }
        await navigate(to: entry.path)
    }

    func create(name: String, directory: Bool) async throws {
        let validName = try RemotePath.validatedName(name)
        let path = RemotePath.join(currentPath, validName)
        if directory {
            _ = try await client.createDirectory(path: path)
        } else {
            _ = try await client.createFile(path: path)
        }
        notify(directory ? "文件夹已创建" : "文件已创建")
        await refreshFiles()
    }

    func transferSelected(destination: String, copy: Bool, overwrite: Bool) async throws {
        let selected = selectedEntries
        guard !selected.isEmpty else { return }
        let rawDestination = destination.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmed = if selected.count > 1 && (rawDestination.isEmpty || rawDestination == "/") {
            ""
        } else {
            try RemotePath.validatedRelativePath(destination)
        }
        if selected.count == 1, let entry = selected.first {
            if copy {
                _ = try await client.copy(source: entry.path, destination: trimmed, overwrite: overwrite)
            } else {
                _ = try await client.move(source: entry.path, destination: trimmed, overwrite: overwrite)
            }
        } else {
            var failures: [String] = []
            for entry in selected {
                let target = RemotePath.join(trimmed, entry.name)
                do {
                    if copy {
                        _ = try await client.copy(
                            source: entry.path,
                            destination: target,
                            overwrite: overwrite
                        )
                    } else {
                        _ = try await client.move(
                            source: entry.path,
                            destination: target,
                            overwrite: overwrite
                        )
                    }
                } catch {
                    failures.append(entry.name)
                }
            }
            clearSelection()
            await refreshFiles()
            if !failures.isEmpty {
                throw BatchOperationError(
                    operation: copy ? "复制" : "移动",
                    failedNames: failures
                )
            }
            notify("已\(copy ? "复制" : "移动") \(selected.count) 个项目")
            return
        }
        let operationName = copy ? "复制" : "移动"
        notify("已\(operationName) \(selected.count) 个项目")
        clearSelection()
        await refreshFiles()
    }

    func deleteSelected() async {
        let selected = selectedEntries
        guard !selected.isEmpty else { return }
        var failures: [String] = []
        for entry in selected {
            do {
                _ = try await client.delete(path: entry.path, recursive: entry.isDirectory)
            } catch {
                failures.append(entry.name)
                if error as? APIError == .unauthorized || error as? APIError == .noSession {
                    handleSessionError(error)
                    break
                }
            }
        }
        clearSelection()
        await refreshFiles()
        if failures.isEmpty {
            notify("已删除 \(selected.count) 个项目")
        } else {
            show(BatchOperationError(operation: "删除", failedNames: failures))
        }
    }

    func loadText(for entry: RemoteFileEntry) async throws -> TextContentResponse {
        try await client.readText(path: entry.path)
    }

    func saveText(path: String, content: String) async throws {
        _ = try await client.saveText(path: path, content: content)
        notify("文本已保存")
        await refreshFiles()
    }

    func loadBinaryChunk(path: String, offset: UInt64) async throws -> BinaryChunkResponse {
        try await client.readBinaryChunk(path: path, offset: offset)
    }

    func saveBinaryChunk(
        _ chunk: BinaryChunkResponse,
        data: Data
    ) async throws -> BinaryChunkResponse {
        let saved = try await client.saveBinaryChunk(chunk, data: data)
        notify("十六进制分页已保存")
        await refreshFiles()
        return saved
    }

    func preparePreview(for entry: RemoteFileEntry) async {
        guard entry.canPreviewMedia, !isPreparingPreview else { return }
        guard entry.size <= Self.maxPreviewBytes else {
            show(MediaPreparationError.tooLarge)
            return
        }
        let available = try? FileManager.default.temporaryDirectory.resourceValues(
            forKeys: [.volumeAvailableCapacityForImportantUsageKey]
        ).volumeAvailableCapacityForImportantUsage
        let required = Int64(clamping: entry.size) + Self.previewSpaceReserve
        guard available.map({ $0 >= required }) != false else {
            show(MediaPreparationError.insufficientSpace)
            return
        }
        isPreparingPreview = true
        closePreview()
        let transferID = beginTransfer(
            fileName: entry.name,
            remotePath: entry.path,
            direction: .download,
            totalBytes: Int64(clamping: entry.size)
        )
        defer {
            finishTransfer(id: transferID)
            isPreparingPreview = false
        }
        do {
            let (temporaryURL, response) = try await client.download(remotePath: entry.path) {
                [weak self] sample in
                Task { @MainActor [weak self] in
                    self?.updateTransfer(id: transferID, sample: sample)
                }
            }
            let byteCount = (response as? HTTPURLResponse)?
                .value(forHTTPHeaderField: "Content-Length")
                .flatMap(UInt64.init) ?? entry.size
            addTransfer(
                fileName: entry.name,
                remotePath: entry.path,
                direction: .download,
                byteCount: byteCount,
                succeeded: true
            )
            preparedPreview = PreparedMediaPreview(entry: entry, localURL: temporaryURL)
        } catch {
            addTransfer(
                fileName: entry.name,
                remotePath: entry.path,
                direction: .download,
                byteCount: 0,
                succeeded: false
            )
            handleSessionError(error)
        }
    }

    func closePreview() {
        if let url = preparedPreview?.localURL {
            try? FileManager.default.removeItem(at: url)
        }
        preparedPreview = nil
    }

    func upload(urls: [URL], unzipArchives: Bool, overwrite: Bool) async {
        guard !urls.isEmpty else { return }
        await runBounded(urls, limit: Self.maxConcurrentTransfers) { [weak self] url in
            await self?.uploadOne(url: url, unzipArchives: unzipArchives, overwrite: overwrite)
        }
        notify("上传任务已完成")
        await refreshFiles()
    }

    func downloadSelected(to destination: URL, destinationIsDirectory: Bool) async {
        let selected = selectedEntries
        guard !selected.isEmpty else { return }
        let accessed = destination.startAccessingSecurityScopedResource()
        defer {
            if accessed { destination.stopAccessingSecurityScopedResource() }
        }
        let jobs = selected.map { entry in
            let target = destinationIsDirectory
                ? destination.appending(component: Self.downloadName(for: entry))
                : destination
            return DownloadJob(entry: entry, destination: target)
        }
        await runBounded(jobs, limit: Self.maxConcurrentTransfers) { [weak self] job in
            await self?.downloadOne(job)
        }
        clearSelection()
        notify("下载任务已完成")
    }

    private func uploadOne(url: URL, unzipArchives: Bool, overwrite: Bool) async {
        var transferID: UUID?
        let accessed = url.startAccessingSecurityScopedResource()
        defer {
            if accessed { url.stopAccessingSecurityScopedResource() }
        }
        do {
            let name = try RemotePath.validatedName(url.lastPathComponent)
            let remotePath = RemotePath.join(currentPath, name)
            let unzip = unzipArchives && url.pathExtension.lowercased() == "zip"
            let fileSize = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize
                .map(Int64.init)
            let id = beginTransfer(
                fileName: name,
                remotePath: unzip ? currentPath : remotePath,
                direction: .upload,
                totalBytes: fileSize
            )
            transferID = id
            let response = try await client.upload(
                localURL: url,
                remotePath: unzip ? currentPath : remotePath,
                overwrite: overwrite,
                unzip: unzip
            ) { [weak self] sample in
                Task { @MainActor [weak self] in
                    self?.updateTransfer(id: id, sample: sample)
                }
            }
            addTransfer(
                fileName: name,
                remotePath: response.path,
                direction: .upload,
                byteCount: response.size,
                succeeded: true
            )
        } catch {
            addTransfer(
                fileName: url.lastPathComponent,
                remotePath: currentPath,
                direction: .upload,
                byteCount: 0,
                succeeded: false
            )
            handleSessionError(error)
        }
        if let transferID { finishTransfer(id: transferID) }
    }

    private func downloadOne(_ job: DownloadJob) async {
        let entry = job.entry
        let transferID = beginTransfer(
            fileName: entry.name,
            remotePath: entry.path,
            direction: .download,
            totalBytes: Int64(clamping: entry.size)
        )
        defer { finishTransfer(id: transferID) }
        do {
            let (temporaryURL, response) = try await client.download(remotePath: entry.path) {
                [weak self] sample in
                Task { @MainActor [weak self] in
                    self?.updateTransfer(id: transferID, sample: sample)
                }
            }
            defer { try? FileManager.default.removeItem(at: temporaryURL) }
            try DownloadedFileInstaller.install(from: temporaryURL, at: job.destination)
            let byteCount = (response as? HTTPURLResponse)?
                .value(forHTTPHeaderField: "Content-Length")
                .flatMap(UInt64.init) ?? entry.size
            addTransfer(
                fileName: job.destination.lastPathComponent,
                remotePath: entry.path,
                direction: .download,
                byteCount: byteCount,
                succeeded: true
            )
        } catch {
            addTransfer(
                fileName: entry.name,
                remotePath: entry.path,
                direction: .download,
                byteCount: 0,
                succeeded: false
            )
            handleSessionError(error)
        }
    }

    private func runBounded<Item: Sendable>(
        _ items: [Item],
        limit: Int,
        operation: @escaping @MainActor @Sendable (Item) async -> Void
    ) async {
        precondition(limit > 0)
        await withTaskGroup(of: Void.self) { group in
            var nextIndex = 0
            let initialCount = min(limit, items.count)
            for _ in 0..<initialCount {
                let item = items[nextIndex]
                nextIndex += 1
                group.addTask { await operation(item) }
            }
            while await group.next() != nil {
                guard nextIndex < items.count else { continue }
                let item = items[nextIndex]
                nextIndex += 1
                group.addTask { await operation(item) }
            }
        }
    }

    private static func downloadName(for entry: RemoteFileEntry) -> String {
        entry.isDirectory ? "\(entry.name).zip" : entry.name
    }

    func show(_ error: Error) {
        alertMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
    }

    private func finishAuthentication(_ session: SessionCredential) {
        sessionEmail = session.email
        preference?.lastEmail = session.email
        currentPath = ""
        preference?.lastRemotePath = ""
        launchState = .signedIn
        saveContext()
    }

    private func clearSession() {
        launchState = .signedOut
        sessionEmail = ""
        entries.removeAll()
        selection.removeAll()
        selectionAnchor = nil
    }

    private func handleSessionError(_ error: Error) {
        if error as? APIError == .unauthorized || error as? APIError == .noSession {
            clearSession()
        }
        show(error)
    }

    private func notify(_ message: String) {
        transientTask?.cancel()
        transientMessage = message
        transientTask = Task {
            try? await Task.sleep(for: .seconds(2.5))
            guard !Task.isCancelled else { return }
            transientMessage = nil
        }
    }

    private func addTransfer(
        fileName: String,
        remotePath: String,
        direction: TransferDirection,
        byteCount: UInt64,
        succeeded: Bool
    ) {
        guard let modelContext else { return }
        modelContext.insert(
            TransferRecord(
                fileName: fileName,
                remotePath: remotePath,
                direction: direction,
                byteCount: Int64(clamping: byteCount),
                succeeded: succeeded
            )
        )
        do {
            let descriptor = FetchDescriptor<TransferRecord>(
                sortBy: [SortDescriptor(\.completedAt, order: .reverse)]
            )
            let records = try modelContext.fetch(descriptor)
            for record in records.dropFirst(500) {
                modelContext.delete(record)
            }
        } catch {
            alertMessage = "无法整理本地传输记录：\(error.localizedDescription)"
        }
        saveContext()
    }

    private func beginTransfer(
        fileName: String,
        remotePath: String,
        direction: TransferDirection,
        totalBytes: Int64?
    ) -> UUID {
        let id = UUID()
        activeTransferProgress[id] = ActiveTransferProgress(
            id: id,
            fileName: fileName,
            remotePath: remotePath,
            direction: direction,
            bytesTransferred: 0,
            totalBytes: totalBytes.flatMap { $0 > 0 ? $0 : nil },
            currentBytesPerSecond: 0,
            averageBytesPerSecond: 0
        )
        transferRateEstimators[id] = TransferRateEstimator()
        return id
    }

    private func updateTransfer(id: UUID, sample: TransferProgressSample) {
        guard var transfer = activeTransferProgress[id],
              var estimator = transferRateEstimators[id] else { return }
        let rates = estimator.sample(
            bytes: sample.bytesTransferred,
            elapsedNanoseconds: sample.elapsedNanoseconds
        )
        transfer.bytesTransferred = max(0, sample.bytesTransferred)
        if let total = sample.totalBytes, total > 0 { transfer.totalBytes = total }
        transfer.currentBytesPerSecond = rates.currentBytesPerSecond
        transfer.averageBytesPerSecond = rates.averageBytesPerSecond
        transferRateEstimators[id] = estimator
        activeTransferProgress[id] = transfer
    }

    private func finishTransfer(id: UUID) {
        activeTransferProgress.removeValue(forKey: id)
        transferRateEstimators.removeValue(forKey: id)
    }

    private func saveContext() {
        do {
            try modelContext?.save()
        } catch {
            alertMessage = "无法保存本地设置：\(error.localizedDescription)"
        }
    }

}

private struct BatchOperationError: LocalizedError {
    let operation: String
    let failedNames: [String]

    var errorDescription: String? {
        let preview = failedNames.prefix(3).joined(separator: "、")
        let remainder = failedNames.count > 3 ? "等 \(failedNames.count) 项" : ""
        return "批量\(operation)未全部完成：\(preview)\(remainder)"
    }
}

struct PreparedMediaPreview: Identifiable, Sendable {
    let id = UUID()
    let entry: RemoteFileEntry
    let localURL: URL
}

private enum MediaPreparationError: LocalizedError {
    case tooLarge
    case insufficientSpace

    var errorDescription: String? {
        switch self {
        case .tooLarge:
            "媒体文件超过 8 GiB 预览上限，请下载后使用系统应用打开。"
        case .insufficientSpace:
            "临时磁盘空间不足，请释放空间后重试或直接下载文件。"
        }
    }
}

private extension String {
    var nilIfEmpty: String? {
        isEmpty ? nil : self
    }
}
