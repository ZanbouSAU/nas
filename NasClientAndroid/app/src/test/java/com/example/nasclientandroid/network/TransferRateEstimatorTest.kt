package com.example.nasclientandroid.network

import org.junit.Assert.assertEquals
import org.junit.Test

class TransferRateEstimatorTest {
    @Test
    fun `reports smoothed current and average bytes per second`() {
        val estimator = TransferRateEstimator()

        val first = estimator.sample(1_000_000, 1_000_000_000)
        val second = estimator.sample(3_000_000, 2_000_000_000)

        assertEquals(1_000_000, first.currentBytesPerSecond)
        assertEquals(1_000_000, first.averageBytesPerSecond)
        assertEquals(1_300_000, second.currentBytesPerSecond)
        assertEquals(1_500_000, second.averageBytesPerSecond)
    }

    @Test
    fun `resets safely when a request body is retried`() {
        val estimator = TransferRateEstimator()
        estimator.sample(2_000_000, 2_000_000_000)

        val retried = estimator.sample(500_000, 500_000_000)

        assertEquals(1_000_000, retried.currentBytesPerSecond)
        assertEquals(1_000_000, retried.averageBytesPerSecond)
    }
}
