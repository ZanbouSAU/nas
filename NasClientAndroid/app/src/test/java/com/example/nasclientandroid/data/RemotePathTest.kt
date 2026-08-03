package com.example.nasclientandroid.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class RemotePathTest {
    @Test
    fun `normalizes separators and joins a validated component`() {
        assertEquals("docs/work", RemotePath.normalize("/docs\\work/"))
        assertEquals("docs/work/report.txt", RemotePath.join("docs/work", " report.txt "))
        assertEquals("docs/work", RemotePath.parent("docs/work/report.txt"))
        assertEquals("", RemotePath.parent("report.txt"))
    }

    @Test
    fun `rejects traversal empty components and separators in a name`() {
        listOf("../secret", "safe/../secret", "safe//secret", "./file").forEach { path ->
            assertThrows(path, IllegalArgumentException::class.java) {
                RemotePath.normalize(path)
            }
        }
        listOf("../secret", "a/b", "a\\b", "\u0000name").forEach { name ->
            assertThrows(name, IllegalArgumentException::class.java) {
                RemotePath.validateName(name)
            }
        }
    }

    @Test
    fun `rejects cross-platform reserved and ambiguous names`() {
        listOf("CON", "con.txt", "LPT9.log", "trailing.").forEach { name ->
            assertThrows(name, IllegalArgumentException::class.java) {
                RemotePath.validateName(name)
            }
        }
        assertEquals("trimmed", RemotePath.validateName(" trimmed "))
    }
}
