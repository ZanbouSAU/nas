package com.example.nasclientandroid.data

import java.time.Instant
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ModelsTest {
    @Test
    fun `only allowlisted extensions are offered to the text editor`() {
        assertTrue(entry("README.md").isLikelyEditableText)
        assertTrue(entry("main.rs").isLikelyEditableText)
        assertFalse(entry("photo.jpg").isLikelyEditableText)
        assertFalse(entry("payload.exe").isLikelyEditableText)
        assertFalse(entry("notes.txt", directory = true).isLikelyEditableText)
    }

    @Test
    fun `classifies native image and media preview formats`() {
        assertTrue(entry("photo.heic").isPreviewableImage)
        assertTrue(entry("music.flac").isPlayableMedia)
        assertTrue(entry("audio.aiff").isPlayableMedia)
        assertTrue(entry("movie.mov").canPreviewMedia)
        assertFalse(entry("payload.exe").canPreviewMedia)
        assertFalse(entry("folder.mov", directory = true).canPreviewMedia)
    }

    private fun entry(name: String, directory: Boolean = false) = RemoteFileEntry(
        name = name,
        path = name,
        isDirectory = directory,
        size = 0,
        modifiedAt = Instant.EPOCH,
    )
}
