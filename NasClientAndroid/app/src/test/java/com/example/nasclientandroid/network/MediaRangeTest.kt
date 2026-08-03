package com.example.nasclientandroid.network

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class MediaRangeTest {
    @Test
    fun wholeResourceOmitsRangeHeader() {
        assertNull(mediaRangeHeader(position = 0, requestedLength = null))
    }

    @Test
    fun openEndedRangeStartsAtRequestedPosition() {
        assertEquals("bytes=4096-", mediaRangeHeader(position = 4096, requestedLength = null))
    }

    @Test
    fun boundedRangeUsesInclusiveEnd() {
        assertEquals("bytes=4096-6143", mediaRangeHeader(position = 4096, requestedLength = 2048))
    }

    @Test
    fun overflowingEndIsSafelyClamped() {
        assertEquals(
            "bytes=${Long.MAX_VALUE - 1}-${Long.MAX_VALUE}",
            mediaRangeHeader(position = Long.MAX_VALUE - 1, requestedLength = 8),
        )
    }

    @Test
    fun invalidRangesAreRejected() {
        assertThrows(IllegalArgumentException::class.java) {
            mediaRangeHeader(position = -1, requestedLength = null)
        }
        assertThrows(IllegalArgumentException::class.java) {
            mediaRangeHeader(position = 0, requestedLength = 0)
        }
    }
}
