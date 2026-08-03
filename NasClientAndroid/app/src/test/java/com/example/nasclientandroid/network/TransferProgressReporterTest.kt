package com.example.nasclientandroid.network

import org.junit.Assert.assertEquals
import org.junit.Test

class TransferProgressReporterTest {
    @Test
    fun `throttles intermediate samples and always reports completion`() {
        var now = 1_000_000_000L
        val samples = mutableListOf<TransferProgressSample>()
        val reporter = TransferProgressReporter(1_000, samples::add) { now }

        reporter.start()
        now += 100_000_000
        reporter.record(100)
        now += 100_000_000
        reporter.record(200)
        now += 1
        reporter.record(1_000)

        assertEquals(listOf(0L, 200L, 1_000L), samples.map { it.bytesTransferred })
        assertEquals(1_000L, samples.last().totalBytes)
    }
}
