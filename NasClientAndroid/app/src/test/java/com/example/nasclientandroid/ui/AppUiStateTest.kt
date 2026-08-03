package com.example.nasclientandroid.ui

import com.example.nasclientandroid.data.RemoteFileEntry
import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AppUiStateTest {
    @Test
    fun `single and multiple selection expose deterministic entries`() {
        val alpha = entry("alpha.txt")
        val beta = entry("beta.mov")

        val single = AppUiState(entries = listOf(beta, alpha), selectedPaths = setOf(alpha.path))
        assertEquals(alpha, single.selectedEntry)
        assertEquals(listOf(alpha), single.selectedEntries)

        val multiple = single.copy(selectedPaths = setOf(alpha.path, beta.path))
        assertNull(multiple.selectedEntry)
        assertEquals(listOf(alpha, beta), multiple.selectedEntries)
    }

    private fun entry(name: String) = RemoteFileEntry(
        name = name,
        path = name,
        isDirectory = false,
        size = 1,
        modifiedAt = Instant.EPOCH,
    )
}
