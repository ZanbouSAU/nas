package com.example.nasclientandroid.ui.screens

import org.junit.Assert.assertEquals
import org.junit.Test

class HexEditorLayoutTest {
    @Test
    fun `chooses largest complete row that fits measured width`() {
        // “FF FF …” uses 3*n-1 character cells in a true monospace font.
        assertEquals(
            6,
            calculateBytesPerRow(17) { probe -> probe.length },
        )
        assertEquals(
            16,
            calculateBytesPerRow(1_000) { probe -> probe.length },
        )
        assertEquals(
            4,
            calculateBytesPerRow(1) { probe -> probe.length },
        )
    }

    @Test
    fun `formatter keeps every complete row at fixed byte count`() {
        val lines = ByteArray(25) { it.toByte() }.toEditableHex(bytesPerRow = 8).lines()
        assertEquals(listOf(8, 8, 8, 1), lines.map { line -> line.split(' ').size })
    }
}
