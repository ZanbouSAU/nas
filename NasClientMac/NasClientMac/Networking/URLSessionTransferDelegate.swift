import Foundation

/// 跨 URLSession 回调线程聚合进度，并把界面通知限制为每 200 ms 至多一次。
///
/// `NSLock` 只保护少量整数状态；回调在锁外执行，避免界面代码重入时形成死锁。
private final class ProgressReporter: @unchecked Sendable {
    private let lock = NSLock()
    private let startedAt = DispatchTime.now().uptimeNanoseconds
    private let callback: @Sendable (TransferProgressSample) -> Void
    private var lastReportedAt: UInt64
    private var lastBytes: Int64 = 0
    private var lastTotal: Int64?

    init(callback: @escaping @Sendable (TransferProgressSample) -> Void) {
        self.callback = callback
        lastReportedAt = startedAt
    }

    func report(bytes: Int64, total: Int64, force: Bool = false) {
        let now = DispatchTime.now().uptimeNanoseconds
        let knownTotal = total > 0 ? total : nil
        lock.lock()
        lastBytes = max(0, bytes)
        if let knownTotal { lastTotal = knownTotal }
        let reachedKnownTotal = knownTotal.map { bytes >= $0 } ?? false
        let shouldReport = force || now - lastReportedAt >= 200_000_000 || reachedKnownTotal
        if shouldReport { lastReportedAt = now }
        let sample = TransferProgressSample(
            bytesTransferred: lastBytes,
            totalBytes: lastTotal,
            elapsedNanoseconds: now - startedAt
        )
        lock.unlock()
        if shouldReport { callback(sample) }
    }

    func finish() {
        lock.lock()
        let bytes = lastBytes
        let total = lastTotal
        lock.unlock()
        report(bytes: bytes, total: total ?? -1, force: true)
    }
}

/// 把 URLSession 上传字节回调转换为统一的传输进度样本。
final class UploadProgressDelegate: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    private let reporter: ProgressReporter

    init(callback: @escaping @Sendable (TransferProgressSample) -> Void) {
        reporter = ProgressReporter(callback: callback)
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didSendBodyData bytesSent: Int64,
        totalBytesSent: Int64,
        totalBytesExpectedToSend: Int64
    ) {
        reporter.report(bytes: totalBytesSent, total: totalBytesExpectedToSend)
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: (any Error)?
    ) {
        reporter.finish()
    }
}

/// 使用一次性、带 session-level delegate 的 URLSession 执行下载。
///
/// async `URLSession.download(from:delegate:)` 的参数类型只是 `URLSessionTaskDelegate`；在
/// 部分 Foundation 版本中，作为单任务 delegate 传入的 `URLSessionDownloadDelegate`
/// 不会收到下载专用的 `didWriteData` 回调。把本对象安装为 session delegate 可确保累计
/// 字节回调稳定到达，同时必须在 `didFinishDownloadingTo` 返回前接管系统临时文件。
final class DownloadProgressDelegate: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let reporter: ProgressReporter
    private let lock = NSLock()
    private var continuation: CheckedContinuation<(URL, URLResponse), any Error>?
    private var session: URLSession?
    private var task: URLSessionDownloadTask?
    private var controlledURL: URL?
    private var downloadedURL: URL?
    private var fileError: (any Error)?
    private var cancelled = false

    init(callback: @escaping @Sendable (TransferProgressSample) -> Void) {
        reporter = ProgressReporter(callback: callback)
    }

    func download(
        from url: URL,
        configuration: URLSessionConfiguration,
        to controlledURL: URL
    ) async throws -> (URL, URLResponse) {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let session = URLSession(
                    configuration: configuration,
                    delegate: self,
                    delegateQueue: nil
                )
                let task = session.downloadTask(with: url)

                lock.lock()
                self.continuation = continuation
                self.session = session
                self.task = task
                self.controlledURL = controlledURL
                let shouldCancel = cancelled || Task.isCancelled
                lock.unlock()

                if shouldCancel {
                    // A suspended URLSessionTask is not guaranteed to deliver completion after
                    // cancellation on every Foundation version. Resume first so the continuation
                    // always receives `didCompleteWithError`.
                    task.resume()
                    task.cancel()
                } else {
                    task.resume()
                }
            }
        } onCancel: {
            lock.lock()
            cancelled = true
            let task = task
            lock.unlock()
            task?.cancel()
        }
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        reporter.report(bytes: totalBytesWritten, total: totalBytesExpectedToWrite)
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didFinishDownloadingTo location: URL
    ) {
        reporter.report(
            bytes: downloadTask.countOfBytesReceived,
            total: downloadTask.countOfBytesExpectedToReceive,
            force: true
        )

        lock.lock()
        let controlledURL = controlledURL
        lock.unlock()

        guard let controlledURL else {
            lock.lock()
            fileError = APIError.invalidDownload
            lock.unlock()
            return
        }

        do {
            try FileManager.default.moveItem(at: location, to: controlledURL)
            lock.lock()
            downloadedURL = controlledURL
            lock.unlock()
        } catch {
            lock.lock()
            fileError = error
            lock.unlock()
        }
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: (any Error)?
    ) {
        reporter.finish()

        lock.lock()
        let continuation = continuation
        self.continuation = nil
        let downloadedURL = downloadedURL
        let fileError = fileError
        let response = task.response
        self.task = nil
        let ownedSession = self.session
        self.session = nil
        lock.unlock()

        ownedSession?.finishTasksAndInvalidate()

        guard let continuation else { return }
        if let error {
            continuation.resume(throwing: error)
        } else if let fileError {
            continuation.resume(throwing: fileError)
        } else if let downloadedURL, let response {
            continuation.resume(returning: (downloadedURL, response))
        } else {
            continuation.resume(throwing: APIError.invalidDownload)
        }
    }
}
