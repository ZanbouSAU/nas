package com.example.nasclientandroid.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ServerAddressTest {
    @Test
    fun `https host and optional base path are normalized`() {
        val address = ServerAddress.parse(" https://nas.example.com:8443/base/ ")

        assertEquals("https://nas.example.com:8443/base", address.displayValue)
        assertFalse(address.usesUnencryptedHttp)
        assertEquals(
            "https://nas.example.com:8443/base/api/files/list?path=a%2Fb",
            address.endpoint("api/files/list", mapOf("path" to "a/b")).toString(),
        )
    }

    @Test
    fun `http accepts loopback emulator and private network literals`() {
        listOf(
            "http://localhost:6182",
            "http://127.0.0.1:6182",
            "http://10.0.2.2:6182",
            "http://169.254.1.2:6182",
            "http://172.16.0.1:6182",
            "http://172.31.255.255:6182",
            "http://192.168.50.2:6182",
            "http://[::1]:6182",
            "http://[fd12::1]:6182",
        ).forEach { raw ->
            assertTrue("$raw should be accepted", ServerAddress.parse(raw).usesUnencryptedHttp)
        }
    }

    @Test
    fun `http rejects public and ambiguous hostnames`() {
        listOf(
            "http://example.com",
            "http://8.8.8.8",
            "http://172.15.0.1",
            "http://172.32.0.1",
            "http://nas",
        ).forEach { raw ->
            assertThrows(raw, IllegalArgumentException::class.java) {
                ServerAddress.parse(raw)
            }
        }
    }

    @Test
    fun `address rejects credentials query fragment and control characters`() {
        listOf(
            "https://user:password@example.com",
            "https://example.com?redirect=https://evil.example",
            "https://example.com/#fragment",
            "https://example.com/\u0000",
        ).forEach { raw ->
            assertThrows(raw, IllegalArgumentException::class.java) {
                ServerAddress.parse(raw)
            }
        }
    }
}
