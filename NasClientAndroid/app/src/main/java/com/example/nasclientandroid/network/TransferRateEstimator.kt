package com.example.nasclientandroid.network

/** 当前指数平滑速度与任务开始以来的平均速度，单位均为字节每秒。 */
data class TransferRates(
    val currentBytesPerSecond: Long,
    val averageBytesPerSecond: Long,
)

/** 对上传和下载的单调时间采样计算平滑当前速率及全程平均速率。 */
class TransferRateEstimator {
    private var lastBytes = 0L
    private var lastElapsedNanos = 0L
    private var smoothedBytesPerSecond = 0.0

    @Synchronized
    fun sample(bytesTransferred: Long, elapsedNanos: Long): TransferRates {
        if (bytesTransferred < lastBytes || elapsedNanos < lastElapsedNanos) reset()
        if (elapsedNanos > lastElapsedNanos && bytesTransferred >= lastBytes) {
            val deltaBytes = bytesTransferred - lastBytes
            val deltaNanos = elapsedNanos - lastElapsedNanos
            val instantaneous = deltaBytes.toDouble() * NANOS_PER_SECOND / deltaNanos
            smoothedBytesPerSecond = if (smoothedBytesPerSecond == 0.0) instantaneous else {
                SMOOTHING_WEIGHT * instantaneous +
                    (1.0 - SMOOTHING_WEIGHT) * smoothedBytesPerSecond
            }
        }
        lastBytes = bytesTransferred
        lastElapsedNanos = elapsedNanos
        val average = if (elapsedNanos > 0) {
            bytesTransferred.toDouble() * NANOS_PER_SECOND / elapsedNanos
        } else 0.0
        return TransferRates(
            smoothedBytesPerSecond.toLong().coerceAtLeast(0),
            average.toLong().coerceAtLeast(0),
        )
    }

    private fun reset() {
        lastBytes = 0
        lastElapsedNanos = 0
        smoothedBytesPerSecond = 0.0
    }

    private companion object {
        const val NANOS_PER_SECOND = 1_000_000_000.0
        const val SMOOTHING_WEIGHT = 0.3
    }
}
