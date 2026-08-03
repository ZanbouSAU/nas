package com.example.nasclientandroid.network

/** 从单调时钟产生的传输样本，不依赖可能被校时修改的系统墙上时间。 */
data class TransferProgressSample(
    val bytesTransferred: Long,
    val totalBytes: Long?,
    val elapsedNanos: Long,
)

/**
 * 将高频流式读写压缩为约每 200 ms 一次的界面采样。
 *
 * 起始和完成样本始终发送；中间样本节流，避免大文件传输触发高频 StateFlow 更新和
 * Compose 重组。调用方应在执行网络 I/O 的同一协程中调用本类。
 */
class TransferProgressReporter(
    private val totalBytes: Long?,
    private val onProgress: (TransferProgressSample) -> Unit,
    private val nanoTime: () -> Long = System::nanoTime,
) {
    private val startedAt = nanoTime()
    private var lastReportedAt = startedAt

    fun start() {
        onProgress(TransferProgressSample(0, totalBytes, 0))
    }

    fun record(bytesTransferred: Long, force: Boolean = false) {
        val now = nanoTime()
        if (force || now - lastReportedAt >= PROGRESS_INTERVAL_NANOS ||
            (totalBytes != null && bytesTransferred >= totalBytes)
        ) {
            onProgress(
                TransferProgressSample(
                    bytesTransferred.coerceAtLeast(0),
                    totalBytes,
                    (now - startedAt).coerceAtLeast(0),
                ),
            )
            lastReportedAt = now
        }
    }

    private companion object {
        const val PROGRESS_INTERVAL_NANOS = 200_000_000L
    }
}
