package com.example.nasclientandroid.network

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import okhttp3.MediaType
import okhttp3.RequestBody
import okio.Buffer
import okio.BufferedSink
import okio.source
import java.io.FileNotFoundException

class ContentUriRequestBody(
    private val contentResolver: ContentResolver,
    private val uri: Uri,
    private val mediaType: MediaType?,
    private val onProgress: (TransferProgressSample) -> Unit = {},
) : RequestBody() {
    private val resolvedContentLength: Long by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        queryContentLength()
    }

    override fun contentType(): MediaType? = mediaType

    override fun contentLength(): Long = resolvedContentLength

    private fun queryContentLength(): Long =
        contentResolver.query(
            uri,
            arrayOf(OpenableColumns.SIZE),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst() && !cursor.isNull(0)) {
                cursor.getLong(0).takeIf { it >= 0 } ?: -1L
            } else {
                -1L
            }
        } ?: -1L

    override fun writeTo(sink: BufferedSink) {
        val stream = contentResolver.openInputStream(uri)
            ?: throw FileNotFoundException("无法打开所选文件。")
        val totalBytes = contentLength().takeIf { it >= 0 }
        var bytesSent = 0L
        val reporter = TransferProgressReporter(totalBytes, onProgress)
        reporter.start()

        stream.source().use { source ->
            val buffer = Buffer()
            while (true) {
                val read = source.read(buffer, COPY_BUFFER_BYTES)
                if (read == -1L) break
                sink.write(buffer, read)
                bytesSent += read
                reporter.record(bytesSent)
            }
        }
        reporter.record(bytesSent, force = true)
    }

    private companion object {
        // Large sequential reads reduce ContentProvider/Okio hand-offs on fast LAN uploads.
        // Okio still emits complete 8 KiB segments promptly, so this does not add latency.
        const val COPY_BUFFER_BYTES = 1024L * 1024L
    }
}
