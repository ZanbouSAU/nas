import Foundation

/// 将 URLSession 的临时下载文件安装到用户在保存面板中授权的准确目标 URL。
///
/// App Sandbox 的 `user-selected.read-write` 权限只保证目标 URL 可写，不能假定目标
/// 目录中的任意旁路暂存文件也已获授权。覆盖文件时使用 Foundation 提供的替换目录；
/// 它位于目标卷并适合交给 `replaceItemAt`，也不会在用户目录遗留隐藏中间文件。
enum DownloadedFileInstaller {
    static func install(
        from source: URL,
        at destination: URL,
        fileManager: FileManager = .default
    ) throws {
        if fileManager.fileExists(atPath: destination.path) {
            let replacementDirectory = try fileManager.url(
                for: .itemReplacementDirectory,
                in: .userDomainMask,
                appropriateFor: destination,
                create: true
            )
            defer { try? fileManager.removeItem(at: replacementDirectory) }
            let staged = replacementDirectory.appending(component: UUID().uuidString)
            try fileManager.copyItem(at: source, to: staged)
            do {
                _ = try fileManager.replaceItemAt(
                    destination,
                    withItemAt: staged,
                    backupItemName: nil,
                    options: []
                )
            } catch {
                try? fileManager.removeItem(at: staged)
                throw error
            }
        } else {
            try fileManager.copyItem(at: source, to: destination)
        }
    }
}
