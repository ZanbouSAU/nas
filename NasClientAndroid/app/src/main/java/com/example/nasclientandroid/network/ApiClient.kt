package com.example.nasclientandroid.network

import android.content.ContentResolver
import android.net.Uri
import com.example.nasclientandroid.data.Challenge
import com.example.nasclientandroid.data.BinaryChunk
import com.example.nasclientandroid.data.FileListing
import com.example.nasclientandroid.data.RemoteFileEntry
import com.example.nasclientandroid.data.ServerAddress
import com.example.nasclientandroid.data.SessionCredential
import com.example.nasclientandroid.data.TextContent
import com.example.nasclientandroid.data.UploadResult
import com.example.nasclientandroid.security.SecureSessionStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.Dispatcher
import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okio.BufferedSource
import okio.buffer
import okio.sink
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.time.Instant
import java.util.UUID
import java.util.Base64
import java.util.concurrent.TimeUnit

sealed class ApiException(message: String, cause: Throwable? = null) : IOException(message, cause) {
    class Server(val status: Int, message: String) : ApiException(message)
    class Transport(message: String, cause: Throwable? = null) : ApiException(message, cause)
    class InvalidResponse(message: String = "服务器返回了无法识别的响应。") :
        ApiException(message)
    data object NoSession : ApiException("登录已过期，请重新登录。")
    data object Unauthorized : ApiException("登录已过期，请重新登录。")
}

/**
 * NasServer HTTP 客户端与会话并发边界。
 *
 * Refresh Token 轮换由 [refreshMutex] 串行化；OkHttp 重定向被禁用，大响应有严格
 * 上限，文件内容则直接在流之间传输。
 */
class ApiClient(
    initialAddress: ServerAddress,
    private val sessionStore: SecureSessionStore,
) {
    @Volatile
    private var address = initialAddress

    @Volatile
    private var credential: SessionCredential? = null

    private val refreshMutex = Mutex()
    private val dispatcher = Dispatcher().apply {
        maxRequests = 24
        maxRequestsPerHost = 6
    }
    private val client = OkHttpClient.Builder()
        .dispatcher(dispatcher)
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.MINUTES)
        .writeTimeout(60, TimeUnit.MINUTES)
        .callTimeout(0, TimeUnit.MILLISECONDS)
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(true)
        .addInterceptor(LocalCleartextInterceptor)
        .build()

    fun currentAddress(): ServerAddress = address

    fun currentCredential(): SessionCredential? = credential

    fun configure(newAddress: ServerAddress) {
        if (address == newAddress) return
        credential = null
        address = newAddress
    }

    suspend fun restoreSession(): SessionCredential? {
        val restored = withContext(Dispatchers.IO) {
            sessionStore.load(address.displayValue)
        }
        credential = restored
        return restored
    }

    suspend fun requestRegistrationCode(email: String): Challenge =
        sendJson(
            method = "POST",
            path = "api/auth/register/code",
            body = JSONObject().put("email", email),
            authenticated = false,
            parser = ::parseChallenge,
        )

    suspend fun register(
        email: String,
        password: String,
        confirmPassword: String,
        fullName: String?,
        challengeId: UUID,
        verificationCode: String,
    ): SessionCredential {
        val response = sendJson(
            method = "POST",
            path = "api/auth/register",
            body = JSONObject()
                .put("email", email)
                .put("password", password)
                .put("confirmPassword", confirmPassword)
                .put("fullName", fullName?.takeIf(String::isNotBlank) ?: JSONObject.NULL)
                .put("challengeId", challengeId.toString())
                .put("verificationCode", verificationCode),
            authenticated = false,
            parser = ::parseCredential,
        )
        return persist(response)
    }

    suspend fun beginLogin(email: String, password: String): Challenge =
        sendJson(
            method = "POST",
            path = "api/auth/login",
            body = JSONObject().put("email", email).put("password", password),
            authenticated = false,
            parser = ::parseChallenge,
        )

    suspend fun verifyLogin(challengeId: UUID, verificationCode: String): SessionCredential {
        val response = sendJson(
            method = "POST",
            path = "api/auth/login/verify",
            body = verificationBody(challengeId, verificationCode),
            authenticated = false,
            parser = ::parseCredential,
        )
        return persist(response)
    }

    suspend fun requestPasswordResetCode(email: String): Challenge =
        sendJson(
            method = "POST",
            path = "api/auth/password/forgot",
            body = JSONObject().put("email", email),
            authenticated = false,
            parser = ::parseChallenge,
        )

    suspend fun resetPassword(
        challengeId: UUID,
        verificationCode: String,
        newPassword: String,
        confirmPassword: String,
    ): String = sendJson(
        method = "POST",
        path = "api/auth/password/reset",
        body = verificationBody(challengeId, verificationCode)
            .put("newPassword", newPassword)
            .put("confirmPassword", confirmPassword),
        authenticated = false,
        parser = ::parseMessage,
    )

    suspend fun requestEmailChange(newEmail: String, currentPassword: String): Challenge =
        sendJson(
            method = "POST",
            path = "api/auth/email/change/code",
            body = JSONObject()
                .put("newEmail", newEmail)
                .put("currentPassword", currentPassword),
            parser = ::parseChallenge,
        )

    suspend fun changeEmail(
        challengeId: UUID,
        verificationCode: String,
    ): SessionCredential {
        val response = sendJson(
            method = "POST",
            path = "api/auth/email/change",
            body = verificationBody(challengeId, verificationCode),
            parser = ::parseCredential,
        )
        return persist(response)
    }

    suspend fun logout() {
        val token = credential?.refreshToken
        try {
            if (token != null) {
                sendJson(
                    method = "POST",
                    path = "api/auth/logout",
                    body = JSONObject().put("refreshToken", token),
                    parser = ::parseMessage,
                )
            }
        } catch (_: ApiException) {
            // Local logout must always succeed even if the server is unreachable.
        } finally {
            clearSession()
        }
    }

    suspend fun logoutAll() {
        sendJson(
            method = "POST",
            path = "api/auth/logout-all",
            body = JSONObject(),
            parser = ::parseMessage,
        )
        clearSession()
    }

    suspend fun deleteAccount(currentPassword: String): String {
        val message = sendJson(
            method = "DELETE",
            path = "api/auth/account",
            body = JSONObject().put("currentPassword", currentPassword),
            parser = ::parseMessage,
        )
        clearSession()
        return message
    }

    suspend fun list(path: String): FileListing =
        send(
            method = "GET",
            path = "api/files/list",
            query = if (path.isEmpty()) emptyMap() else mapOf("path" to path),
            parser = ::parseListing,
        )

    suspend fun createDirectory(path: String): String =
        sendJson("POST", "api/files/mkdir", JSONObject().put("path", path), parser = ::parseMessage)

    suspend fun createFile(path: String): String =
        sendJson(
            "POST",
            "api/files/new-file",
            JSONObject().put("path", path),
            parser = ::parseMessage,
        )

    suspend fun move(source: String, destination: String, overwrite: Boolean): String =
        transfer("api/files/move", source, destination, overwrite)

    suspend fun copy(source: String, destination: String, overwrite: Boolean): String =
        transfer("api/files/copy", source, destination, overwrite)

    suspend fun delete(path: String, recursive: Boolean): String =
        send(
            method = "DELETE",
            path = "api/files/delete",
            query = mapOf("path" to path, "recursive" to recursive.toString()),
            parser = ::parseMessage,
        )

    suspend fun readText(path: String): TextContent =
        send(
            method = "GET",
            path = "api/files/text",
            query = mapOf("path" to path),
            parser = ::parseTextContent,
        )

    suspend fun saveText(path: String, content: String): UploadResult =
        sendJson(
            method = "POST",
            path = "api/files/text",
            body = JSONObject().put("path", path).put("content", content),
            parser = ::parseUpload,
        )

    suspend fun readBinaryChunk(
        path: String,
        offset: Long,
        length: Int = BINARY_PAGE_BYTES,
    ): BinaryChunk = send(
        method = "GET",
        path = "api/files/binary",
        query = mapOf(
            "path" to path,
            "offset" to offset.toString(),
            "length" to length.toString(),
        ),
        parser = ::parseBinaryChunk,
    )

    suspend fun saveBinaryChunk(chunk: BinaryChunk, bytes: ByteArray): BinaryChunk =
        sendJson(
            method = "POST",
            path = "api/files/binary",
            body = JSONObject()
                .put("path", chunk.path)
                .put("offset", chunk.offset)
                .put("expectedSha256", chunk.sha256)
                .put("dataBase64", Base64.getEncoder().encodeToString(bytes)),
            parser = ::parseBinaryChunk,
        )

    suspend fun upload(
        contentResolver: ContentResolver,
        uri: Uri,
        remotePath: String,
        overwrite: Boolean,
        unzip: Boolean,
        onProgress: (TransferProgressSample) -> Unit = {},
    ): UploadResult {
        val mediaType = contentResolver.getType(uri)?.toMediaTypeOrNull()
            ?: OCTET_STREAM
        val requestBody = ContentUriRequestBody(contentResolver, uri, mediaType, onProgress)
        val endpoint = if (unzip) "api/files/upload-zip" else "api/files/upload"
        val method = if (unzip) "POST" else "PUT"
        val query = mapOf("path" to remotePath, "overwrite" to overwrite.toString())
        return sendBody(method, endpoint, query, requestBody) { json ->
            if (unzip) {
                UploadResult(json.getString("path"), json.getLong("totalBytes"))
            } else {
                parseUpload(json)
            }
        }
    }

    suspend fun download(
        contentResolver: ContentResolver,
        destination: Uri,
        remotePath: String,
        onProgress: (TransferProgressSample) -> Unit = {},
    ): Long {
        val request = downloadRequest(remotePath)
        return try {
            withContext(Dispatchers.IO) {
                executeRaw(request).use { response ->
                    validateStatus(response)
                    val output = contentResolver.openOutputStream(destination, "w")
                        ?: throw ApiException.Transport("无法打开下载目标。")
                    output.sink().buffer().use { sink ->
                        val source = response.body.source()
                        val totalBytes = response.body.contentLength().takeIf { it >= 0 }
                        val reporter = TransferProgressReporter(totalBytes, onProgress)
                        val buffer = okio.Buffer()
                        var count = 0L
                        reporter.start()
                        while (true) {
                            val read = source.read(buffer, TRANSFER_BUFFER_BYTES)
                            if (read == -1L) break
                            sink.write(buffer, read)
                            count += read
                            reporter.record(count)
                        }
                        sink.flush()
                        reporter.record(count, force = true)
                        count
                    }
                }
            }
        } catch (error: Exception) {
            // CreateDocument already granted ownership of this URI; remove a partial file.
            runCatching { contentResolver.delete(destination, null, null) }
            throw error
        }
    }

    /** 将媒体预览流式写入应用私有缓存，并在完整落盘后原子改名。 */
    suspend fun downloadToFile(
        destination: File,
        remotePath: String,
        onProgress: (TransferProgressSample) -> Unit = {},
    ): Long {
        val request = downloadRequest(remotePath)
        return withContext(Dispatchers.IO) {
            val parent = destination.parentFile
                ?: throw ApiException.Transport("预览缓存路径无效。")
            if (!parent.exists() && !parent.mkdirs()) {
                throw ApiException.Transport("无法创建预览缓存目录。")
            }
            val temporary = File(parent, ".${destination.name}.${UUID.randomUUID()}.part")
            try {
                executeRaw(request).use { response ->
                    validateStatus(response)
                    var count = 0L
                    temporary.sink().buffer().use { sink ->
                        val source = response.body.source()
                        val totalBytes = response.body.contentLength().takeIf { it >= 0 }
                        val reporter = TransferProgressReporter(totalBytes, onProgress)
                        val buffer = okio.Buffer()
                        reporter.start()
                        while (true) {
                            val read = source.read(buffer, TRANSFER_BUFFER_BYTES)
                            if (read == -1L) break
                            sink.write(buffer, read)
                            count += read
                            reporter.record(count)
                        }
                        sink.flush()
                        reporter.record(count, force = true)
                    }
                    if (!temporary.renameTo(destination)) {
                        throw ApiException.Transport("无法提交预览缓存文件。")
                    }
                    count
                }
            } catch (error: Exception) {
                temporary.delete()
                destination.delete()
                throw error
            }
        }
    }

    private suspend fun downloadRequest(remotePath: String): Request {
        val ticket = send(
            method = "POST",
            path = "api/files/download-ticket",
            query = mapOf("path" to remotePath),
        ) { it.getString("ticket") }
        return Request.Builder()
            .url(address.endpoint("api/files/download-by-ticket", mapOf("ticket" to ticket)))
            .header("Accept", "application/octet-stream")
            .get()
            .build()
    }

    /**
     * Opens one authenticated media range without exposing an access token in a playback URL.
     *
     * A fresh, path-scoped short-lived ticket is issued for every Media3 open/seek. The ticket
     * only needs to be valid when the HTTP request starts, while a long sequential response may
     * continue normally after the ticket expiry instant.
     */
    internal suspend fun openMediaRange(
        remotePath: String,
        position: Long,
        requestedLength: Long?,
    ): Response {
        require(position >= 0) { "媒体 Range 起点不能为负数。" }
        require(requestedLength == null || requestedLength > 0) {
            "媒体 Range 长度必须为正数。"
        }
        val requestBuilder = downloadRequest(remotePath).newBuilder()
        val rangeHeader = mediaRangeHeader(position, requestedLength)
        rangeHeader?.let { range ->
            requestBuilder.header("Range", range)
        }
        return withContext(Dispatchers.IO) {
            val response = executeRaw(requestBuilder.build())
            try {
                validateStatus(response)
                if (rangeHeader != null && response.code != 206) {
                    throw ApiException.InvalidResponse("服务器未接受媒体 Range 请求。")
                }
                response
            } catch (error: Exception) {
                response.close()
                throw error
            }
        }
    }

    private suspend fun transfer(
        endpoint: String,
        source: String,
        destination: String,
        overwrite: Boolean,
    ): String = sendJson(
        "POST",
        endpoint,
        JSONObject()
            .put("source", source)
            .put("dest", destination)
            .put("overwrite", overwrite),
        parser = ::parseMessage,
    )

    private suspend fun <T> sendJson(
        method: String,
        path: String,
        body: JSONObject,
        authenticated: Boolean = true,
        allowsRefresh: Boolean = true,
        parser: (JSONObject) -> T,
    ): T = sendBody(
        method = method,
        path = path,
        query = emptyMap(),
        body = body.toString().toRequestBody(JSON_MEDIA_TYPE),
        authenticated = authenticated,
        allowsRefresh = allowsRefresh,
        parser = parser,
    )

    private suspend fun <T> sendBody(
        method: String,
        path: String,
        query: Map<String, String>,
        body: RequestBody,
        authenticated: Boolean = true,
        allowsRefresh: Boolean = true,
        parser: (JSONObject) -> T,
    ): T {
        var request = buildRequest(method, path, query, body, authenticated)
        var response = executeForJson(request)
        if (response.status == 401 && authenticated && allowsRefresh) {
            refreshCredential(
                force = true,
                rejectedAccessToken = request.bearerToken(),
            )
            request = buildRequest(method, path, query, body, authenticated = true)
            response = executeForJson(request)
        }
        return decode(response, parser)
    }

    private suspend fun <T> send(
        method: String,
        path: String,
        query: Map<String, String> = emptyMap(),
        allowsRefresh: Boolean = true,
        parser: (JSONObject) -> T,
    ): T {
        var request = buildRequest(method, path, query, body = null, authenticated = true)
        var response = executeForJson(request)
        if (response.status == 401 && allowsRefresh) {
            refreshCredential(
                force = true,
                rejectedAccessToken = request.bearerToken(),
            )
            request = buildRequest(method, path, query, body = null, authenticated = true)
            response = executeForJson(request)
        }
        return decode(response, parser)
    }

    private suspend fun buildRequest(
        method: String,
        path: String,
        query: Map<String, String>,
        body: RequestBody?,
        authenticated: Boolean,
    ): Request {
        val builder = Request.Builder()
            .url(address.endpoint(path, query))
            .header("Accept", "application/json")
        if (authenticated) {
            builder.header("Authorization", "Bearer ${ensureCredential().accessToken}")
        }
        val effectiveBody = body ?: when (method) {
            "POST", "PUT", "PATCH" -> EMPTY_REQUEST_BODY
            else -> null
        }
        return builder.method(method, effectiveBody)
            .build()
    }

    private suspend fun ensureCredential(): SessionCredential {
        val current = credential ?: throw ApiException.NoSession
        if (current.expiresAt.isAfter(Instant.now().plusSeconds(REFRESH_SKEW_SECONDS))) {
            return current
        }
        return refreshCredential(force = false, rejectedAccessToken = null)
    }

    private suspend fun refreshCredential(
        force: Boolean,
        rejectedAccessToken: String?,
    ): SessionCredential =
        refreshMutex.withLock {
            // 锁内重新读取 credential：等待期间其他请求可能已完成令牌轮换。
            val current = credential ?: throw ApiException.NoSession
            if (
                force &&
                rejectedAccessToken != null &&
                current.accessToken != rejectedAccessToken
            ) {
                // Another request already rotated this credential while this caller waited.
                return@withLock current
            }
            if (
                !force &&
                current.expiresAt.isAfter(Instant.now().plusSeconds(REFRESH_SKEW_SECONDS))
            ) {
                return@withLock current
            }
            try {
                val refreshed = sendJson(
                    method = "POST",
                    path = "api/auth/refresh",
                    body = JSONObject().put("refreshToken", current.refreshToken),
                    authenticated = false,
                    allowsRefresh = false,
                    parser = ::parseCredential,
                )
                persist(refreshed)
            } catch (error: ApiException.Server) {
                if (error.status == 401) {
                    clearSession()
                    throw ApiException.Unauthorized
                }
                throw error
            }
        }

    private suspend fun executeForJson(request: Request): JsonHttpResponse =
        withContext(Dispatchers.IO) {
            executeRaw(request).use { response ->
                val source = response.body.source()
                val bytes = source.readByteArrayAtMost(MAX_JSON_BYTES)
                    ?: throw ApiException.InvalidResponse("服务器响应过大。")
                JsonHttpResponse(response.code, bytes.toString(Charsets.UTF_8))
            }
        }

    private fun executeRaw(request: Request): Response =
        try {
            client.newCall(request).execute()
        } catch (error: IOException) {
            throw ApiException.Transport(error.localizedMessage ?: "网络连接失败。", error)
        }

    private fun <T> decode(response: JsonHttpResponse, parser: (JSONObject) -> T): T {
        val json = runCatching {
            if (response.body.isBlank()) JSONObject() else JSONObject(response.body)
        }.getOrElse { throw ApiException.InvalidResponse() }
        if (response.status !in 200..299) {
            val message = json.optString("message").ifBlank { "服务器请求失败。" }
            if (response.status == 401) throw ApiException.Server(401, message)
            throw ApiException.Server(response.status, message)
        }
        return runCatching { parser(json) }
            .getOrElse { throw ApiException.InvalidResponse() }
    }

    private fun validateStatus(response: Response) {
        if (response.code in 200..299) return
        val message = runCatching {
            val bytes = response.body.source().readByteArrayAtMost(MAX_ERROR_BYTES)
                ?: return@runCatching "服务器请求失败。"
            JSONObject(bytes.toString(Charsets.UTF_8)).optString("message")
        }.getOrNull().orEmpty().ifBlank { "服务器请求失败。" }
        throw ApiException.Server(response.code, message)
    }

    private suspend fun persist(value: SessionCredential): SessionCredential {
        withContext(Dispatchers.IO) {
            sessionStore.save(address.displayValue, value)
        }
        credential = value
        return value
    }

    private suspend fun clearSession() {
        withContext(Dispatchers.IO) {
            sessionStore.delete(address.displayValue)
        }
        credential = null
    }

    private fun verificationBody(challengeId: UUID, code: String): JSONObject =
        JSONObject()
            .put("challengeId", challengeId.toString())
            .put("verificationCode", code)

    private fun Request.bearerToken(): String? =
        header("Authorization")
            ?.takeIf { it.startsWith(BEARER_PREFIX) }
            ?.removePrefix(BEARER_PREFIX)

    private fun parseCredential(json: JSONObject) = SessionCredential(
        accessToken = json.getString("accessToken"),
        refreshToken = json.getString("refreshToken"),
        expiresAt = Instant.parse(json.getString("expiresAt")),
        email = json.getString("email"),
    )

    private fun parseChallenge(json: JSONObject) = Challenge(
        challengeId = UUID.fromString(json.getString("challengeId")),
        expiresAt = Instant.parse(json.getString("expiresAt")),
        resendAfterSeconds = json.getLong("resendAfterSeconds"),
        message = json.getString("message"),
    )

    private fun parseListing(json: JSONObject): FileListing {
        val entriesJson = json.getJSONArray("entries")
        val entries = ArrayList<RemoteFileEntry>(entriesJson.length())
        for (index in 0 until entriesJson.length()) {
            entries += parseEntry(entriesJson.getJSONObject(index))
        }
        return FileListing(json.getString("path"), entries)
    }

    private fun parseEntry(json: JSONObject) = RemoteFileEntry(
        name = json.getString("name"),
        path = json.getString("path"),
        isDirectory = json.getBoolean("isDirectory"),
        size = json.getLong("size"),
        modifiedAt = Instant.parse(json.getString("modifiedAtUtc")),
    )

    private fun parseTextContent(json: JSONObject) = TextContent(
        path = json.getString("path"),
        content = json.getString("content"),
        size = json.getLong("size"),
    )

    private fun parseBinaryChunk(json: JSONObject) = BinaryChunk(
        path = json.getString("path"),
        offset = json.getLong("offset"),
        fileSize = json.getLong("fileSize"),
        sha256 = json.getString("sha256"),
        bytes = runCatching { Base64.getDecoder().decode(json.getString("dataBase64")) }
            .getOrElse { throw ApiException.InvalidResponse("服务器返回了无效的二进制分页。") },
    )

    private fun parseUpload(json: JSONObject) =
        UploadResult(json.getString("path"), json.getLong("size"))

    private fun parseMessage(json: JSONObject): String = json.getString("message")

    private data class JsonHttpResponse(val status: Int, val body: String)

    private companion object {
        const val REFRESH_SKEW_SECONDS = 30L
        const val MAX_JSON_BYTES = 8 * 1024 * 1024
        const val MAX_ERROR_BYTES = 64 * 1024
        const val TRANSFER_BUFFER_BYTES = 64L * 1024L
        const val BINARY_PAGE_BYTES = 4 * 1024
        const val BEARER_PREFIX = "Bearer "
        val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
        val OCTET_STREAM = "application/octet-stream".toMediaType()
        val EMPTY_REQUEST_BODY = ByteArray(0).toRequestBody(null)

        val LocalCleartextInterceptor = Interceptor { chain ->
            val url = chain.request().url
            if (url.scheme == "http" && !ServerAddress.isLocalHost(url.host)) {
                throw ApiException.Transport("已阻止向远程主机发送未加密 HTTP 请求。")
            }
            chain.proceed(chain.request())
        }
    }
}

internal fun mediaRangeHeader(position: Long, requestedLength: Long?): String? {
    require(position >= 0) { "媒体 Range 起点不能为负数。" }
    require(requestedLength == null || requestedLength > 0) {
        "媒体 Range 长度必须为正数。"
    }
    if (position == 0L && requestedLength == null) return null
    val end = requestedLength?.let { position.checkedAdd(it - 1) }
    return "bytes=$position-${end?.toString().orEmpty()}"
}

private fun Long.checkedAdd(other: Long): Long =
    try {
        Math.addExact(this, other)
    } catch (_: ArithmeticException) {
        Long.MAX_VALUE
    }

internal fun BufferedSource.readByteArrayAtMost(maxBytes: Int): ByteArray? {
    require(maxBytes >= 0) { "maxBytes must not be negative" }
    if (request(maxBytes.toLong() + 1L)) return null
    return readByteArray()
}
