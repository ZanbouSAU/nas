package com.example.nasclientandroid.network

import okio.Buffer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNull
import org.junit.Test

class BoundedBodyReadTest {
    @Test
    fun shortBodyIsReadWithoutRequiringTheLimit() {
        val expected = """{"message":"ok"}""".toByteArray()
        val source = Buffer().write(expected)

        val actual = source.readByteArrayAtMost(1024)

        assertArrayEquals(expected, actual)
    }

    @Test
    fun bodyAtTheLimitIsAccepted() {
        val expected = ByteArray(16) { it.toByte() }
        val source = Buffer().write(expected)

        val actual = source.readByteArrayAtMost(expected.size)

        assertArrayEquals(expected, actual)
    }

    @Test
    fun oversizedBodyIsRejectedBeforeReadingEverything() {
        val source = Buffer().write(ByteArray(17))

        val actual = source.readByteArrayAtMost(16)

        assertNull(actual)
    }
}
