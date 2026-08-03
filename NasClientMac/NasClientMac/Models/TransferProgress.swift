import Foundation

/// URLSession delegate 产生的单调时间进度样本；未知总大小使用 `nil`。
struct TransferProgressSample: Sendable {
    let bytesTransferred: Int64
    let totalBytes: Int64?
    let elapsedNanoseconds: UInt64
}

/// 单次采样计算出的平滑瞬时速率和从任务开始累计的平均速率。
struct TransferRates: Equatable, Sendable {
    let currentBytesPerSecond: Int64
    let averageBytesPerSecond: Int64
}

/// 使用单调时钟和指数移动平均计算速度，避免系统时钟变化和短时抖动影响界面。
struct TransferRateEstimator: Sendable {
    private var lastBytes: Int64 = 0
    private var lastElapsedNanoseconds: UInt64 = 0
    private var smoothedBytesPerSecond = 0.0

    mutating func sample(bytes: Int64, elapsedNanoseconds: UInt64) -> TransferRates {
        if bytes < lastBytes || elapsedNanoseconds < lastElapsedNanoseconds {
            self = TransferRateEstimator()
        }
        if elapsedNanoseconds > lastElapsedNanoseconds, bytes >= lastBytes {
            let deltaBytes = bytes - lastBytes
            let deltaNanoseconds = elapsedNanoseconds - lastElapsedNanoseconds
            let instantaneous = Double(deltaBytes) * 1_000_000_000 / Double(deltaNanoseconds)
            smoothedBytesPerSecond = smoothedBytesPerSecond == 0
                ? instantaneous
                : 0.3 * instantaneous + 0.7 * smoothedBytesPerSecond
        }
        lastBytes = bytes
        lastElapsedNanoseconds = elapsedNanoseconds
        let average = elapsedNanoseconds > 0
            ? Double(bytes) * 1_000_000_000 / Double(elapsedNanoseconds)
            : 0
        return TransferRates(
            currentBytesPerSecond: Int64(max(0, smoothedBytesPerSecond)),
            averageBytesPerSecond: Int64(max(0, average))
        )
    }
}

/// 一个正在执行的上传或下载的不可变界面快照。
struct ActiveTransferProgress: Identifiable, Equatable, Sendable {
    let id: UUID
    let fileName: String
    let remotePath: String
    let direction: TransferDirection
    var bytesTransferred: Int64
    var totalBytes: Int64?
    var currentBytesPerSecond: Int64
    var averageBytesPerSecond: Int64

    /// 仅在服务端或文件提供者给出可信总大小时返回百分比。
    var fraction: Double? {
        guard let totalBytes, totalBytes > 0 else { return nil }
        return min(max(Double(bytesTransferred) / Double(totalBytes), 0), 1)
    }
}
