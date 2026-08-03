package com.example.nasclientandroid.network

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import okhttp3.Response
import okio.BufferedSource

/**
 * Media3 source backed by the NAS authenticated Range endpoint.
 *
 * Each source owns exactly one OkHttp response. Media3 may create/open another source for a seek;
 * that open obtains a new short-lived download ticket, so neither bearer tokens nor reusable
 * long-lived media URLs are exposed to UI state, logs, or another application.
 */
@OptIn(UnstableApi::class)
class NasMediaDataSource private constructor(
    private val apiClient: ApiClient,
    private val remotePath: String,
) : BaseDataSource(true) {
    private var response: Response? = null
    private var source: BufferedSource? = null
    private var openedDataSpec: DataSpec? = null
    private var remainingBytes = C.LENGTH_UNSET.toLong()

    override fun open(dataSpec: DataSpec): Long {
        check(response == null) { "媒体数据源已打开。" }
        transferInitializing(dataSpec)
        val requestedLength = dataSpec.length.takeUnless { it == C.LENGTH_UNSET.toLong() }
        val openedResponse = try {
            runBlocking(Dispatchers.IO) {
                apiClient.openMediaRange(remotePath, dataSpec.position, requestedLength)
            }
        } catch (error: Exception) {
            if (error is IOException) throw error
            throw IOException(error.localizedMessage ?: "无法打开媒体流。", error)
        }

        response = openedResponse
        source = openedResponse.body.source()
        openedDataSpec = dataSpec
        val responseLength = openedResponse.body.contentLength().takeIf { it >= 0 }
        remainingBytes = requestedLength ?: responseLength ?: C.LENGTH_UNSET.toLong()
        transferStarted(dataSpec)
        return remainingBytes
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (remainingBytes == 0L) return C.RESULT_END_OF_INPUT
        val activeSource = source ?: throw IOException("媒体数据源尚未打开。")
        val requested = if (remainingBytes == C.LENGTH_UNSET.toLong()) {
            length
        } else {
            minOf(length.toLong(), remainingBytes).toInt()
        }
        val read = activeSource.read(buffer, offset, requested)
        if (read == -1) {
            if (remainingBytes > 0) {
                throw IOException("媒体流在声明长度之前中断。")
            }
            remainingBytes = 0
            return C.RESULT_END_OF_INPUT
        }
        if (remainingBytes != C.LENGTH_UNSET.toLong()) remainingBytes -= read
        bytesTransferred(read)
        return read
    }

    override fun getUri(): Uri? = openedDataSpec?.uri

    override fun getResponseHeaders(): Map<String, List<String>> =
        response?.headers?.toMultimap().orEmpty()

    override fun close() {
        val wasOpen = response != null
        try {
            response?.close()
        } finally {
            response = null
            source = null
            openedDataSpec = null
            remainingBytes = C.LENGTH_UNSET.toLong()
            if (wasOpen) transferEnded()
        }
    }

    class Factory(
        private val apiClient: ApiClient,
        private val remotePath: String,
    ) : DataSource.Factory {
        override fun createDataSource(): DataSource = NasMediaDataSource(apiClient, remotePath)
    }
}
