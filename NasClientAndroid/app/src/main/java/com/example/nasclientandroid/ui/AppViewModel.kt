package com.example.nasclientandroid.ui

import android.app.Application
import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.core.net.toUri
import com.example.nasclientandroid.BuildConfig
import com.example.nasclientandroid.data.AppPreferences
import com.example.nasclientandroid.data.ActiveTransfer
import com.example.nasclientandroid.data.BrowserSort
import com.example.nasclientandroid.data.BinaryChunk
import com.example.nasclientandroid.data.Challenge
import com.example.nasclientandroid.data.MainSection
import com.example.nasclientandroid.data.PendingUpload
import com.example.nasclientandroid.data.PreparedMediaPreview
import com.example.nasclientandroid.data.PreferencesRepository
import com.example.nasclientandroid.data.RemoteFileEntry
import com.example.nasclientandroid.data.RemotePath
import com.example.nasclientandroid.data.ServerAddress
import com.example.nasclientandroid.data.SessionCredential
import com.example.nasclientandroid.data.TextContent
import com.example.nasclientandroid.data.ThemePreference
import com.example.nasclientandroid.data.TransferDirection
import com.example.nasclientandroid.data.TransferRecord
import com.example.nasclientandroid.network.ApiClient
import com.example.nasclientandroid.network.NasMediaDataSource
import com.example.nasclientandroid.network.ApiException
import com.example.nasclientandroid.network.TransferProgressSample
import com.example.nasclientandroid.network.TransferRateEstimator
import com.example.nasclientandroid.security.SecureSessionStore
import kotlinx.coroutines.Job
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.supervisorScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.time.Instant
import java.io.File
import java.util.UUID

/**
 * Compose 的不可变界面快照。
 *
 * 派生的过滤和排序结果不持久化，确保服务器列表仍是唯一数据来源。
 */
data class AppUiState(
    val bootstrapped: Boolean = false,
    val theme: ThemePreference = ThemePreference.Dark,
    val serverAddress: String = ServerAddress.DEFAULT,
    val usesUnencryptedHttp: Boolean = true,
    val session: SessionCredential? = null,
    val currentPath: String = "",
    val entries: List<RemoteFileEntry> = emptyList(),
    val selectedPaths: Set<String> = emptySet(),
    val searchText: String = "",
    val sort: BrowserSort = BrowserSort.Name,
    val ascending: Boolean = true,
    val section: MainSection = MainSection.Files,
    val transfers: List<TransferRecord> = emptyList(),
    val activeTransfers: Map<UUID, ActiveTransfer> = emptyMap(),
    val loadingFiles: Boolean = false,
    val busy: Boolean = false,
    val preparedPreview: PreparedMediaPreview? = null,
    val preparingPreview: Boolean = false,
) {
    val selectedEntry: RemoteFileEntry?
        get() = selectedPaths.singleOrNull()?.let { selected ->
            entries.firstOrNull { it.path == selected }
        }

    val selectedEntries: List<RemoteFileEntry>
        get() {
            val visible = visibleEntries.filter { it.path in selectedPaths }
            val visiblePaths = visible.mapTo(mutableSetOf(), RemoteFileEntry::path)
            return visible + entries.filter { it.path in selectedPaths && it.path !in visiblePaths }
        }

    val visibleEntries: List<RemoteFileEntry>
        get() {
            val query = searchText.trim()
            val filtered = if (query.isEmpty()) {
                entries
            } else {
                entries.filter { it.name.contains(query, ignoreCase = true) }
            }
            val comparator = when (sort) {
                BrowserSort.Name -> compareBy<RemoteFileEntry>(
                    { !it.isDirectory },
                    { it.name.lowercase() },
                )
                BrowserSort.Modified -> compareBy<RemoteFileEntry> { it.modifiedAt }
                BrowserSort.Size -> compareBy<RemoteFileEntry> { it.size }
            }
            return if (ascending) filtered.sortedWith(comparator)
            else filtered.sortedWith(comparator.reversed())
        }
}

/**
 * Android 客户端的状态持有者和业务编排层。
 *
 * 网络、磁盘和 ContentResolver 操作由各自组件切换到 IO dispatcher；本类只通过
 * StateFlow 发布不可变状态，并用请求编号阻止过期目录响应覆盖当前页面。
 */
class AppViewModel(application: Application) : AndroidViewModel(application) {
    private val preferencesRepository = PreferencesRepository(application.applicationContext)
    private val apiClient = ApiClient(
        ServerAddress.parse(ServerAddress.DEFAULT),
        SecureSessionStore(application.applicationContext),
    )
    private val contentResolver: ContentResolver = application.contentResolver

    private val _state = MutableStateFlow(AppUiState())
    val state: StateFlow<AppUiState> = _state.asStateFlow()

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 8)
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    private var configuredAddress: String? = null
    private var filesJob: Job? = null
    private var fileRequestId = 0L

    init {
        viewModelScope.launch {
            preferencesRepository.preferences.collect(::applyPreferences)
        }
    }

    fun setTheme(theme: ThemePreference) {
        _state.update { it.copy(theme = theme) }
        viewModelScope.launch { preferencesRepository.setTheme(theme) }
    }

    fun setSection(section: MainSection) {
        _state.update { it.copy(section = section) }
    }

    fun setSearchText(value: String) {
        _state.update { it.copy(searchText = value) }
    }

    fun setSort(value: BrowserSort) {
        _state.update { it.copy(sort = value) }
    }

    fun toggleSortDirection() {
        _state.update { it.copy(ascending = !it.ascending) }
    }

    fun select(entry: RemoteFileEntry) {
        _state.update {
            val updated = if (entry.path in it.selectedPaths) {
                it.selectedPaths - entry.path
            } else {
                it.selectedPaths + entry.path
            }
            it.copy(selectedPaths = updated)
        }
    }

    fun selectOnly(entry: RemoteFileEntry) {
        _state.update { it.copy(selectedPaths = setOf(entry.path)) }
    }

    fun selectAllVisible() {
        _state.update { it.copy(selectedPaths = it.selectedPaths + it.visibleEntries.map(RemoteFileEntry::path)) }
    }

    fun clearSelection() {
        _state.update { it.copy(selectedPaths = emptySet()) }
    }

    suspend fun applyServerAddress(rawValue: String): Boolean {
        val newAddress = try {
            ServerAddress.parse(rawValue)
        } catch (error: IllegalArgumentException) {
            show(error.message ?: "服务器地址无效。")
            return false
        }
        _state.update { it.copy(busy = true) }
        return try {
            apiClient.configure(newAddress)
            configuredAddress = newAddress.displayValue
            preferencesRepository.setServerAddress(newAddress.displayValue)
            val restored = apiClient.restoreSession()
            _state.update {
                it.copy(
                    serverAddress = newAddress.displayValue,
                    usesUnencryptedHttp = newAddress.usesUnencryptedHttp,
                    session = restored,
                    currentPath = "",
                    entries = emptyList(),
                    selectedPaths = emptySet(),
                )
            }
            if (restored != null) refreshFiles()
            true
        } catch (error: Exception) {
            handle(error)
            false
        } finally {
            _state.update { it.copy(busy = false) }
        }
    }

    suspend fun beginLogin(email: String, password: String): Challenge? =
        authOperation { apiClient.beginLogin(normalizeEmail(email), password) }

    suspend fun verifyLogin(challengeId: UUID, code: String): Boolean {
        val session = authOperation { apiClient.verifyLogin(challengeId, asciiCode(code)) }
            ?: return false
        finishAuthentication(session)
        return true
    }

    suspend fun requestRegistrationCode(email: String): Challenge? =
        authOperation { apiClient.requestRegistrationCode(normalizeEmail(email)) }

    suspend fun register(
        email: String,
        password: String,
        confirmation: String,
        fullName: String,
        challengeId: UUID,
        code: String,
    ): Boolean {
        val session = authOperation {
            apiClient.register(
                normalizeEmail(email),
                password,
                confirmation,
                fullName.trim().ifEmpty { null },
                challengeId,
                asciiCode(code),
            )
        } ?: return false
        finishAuthentication(session)
        return true
    }

    suspend fun requestPasswordResetCode(email: String): Challenge? =
        authOperation { apiClient.requestPasswordResetCode(normalizeEmail(email)) }

    suspend fun resetPassword(
        challengeId: UUID,
        code: String,
        password: String,
        confirmation: String,
    ): Boolean {
        val message = authOperation {
            apiClient.resetPassword(
                challengeId,
                asciiCode(code),
                password,
                confirmation,
            )
        } ?: return false
        show(message)
        return true
    }

    suspend fun requestEmailChange(newEmail: String, currentPassword: String): Challenge? =
        authOperation {
            apiClient.requestEmailChange(normalizeEmail(newEmail), currentPassword)
        }

    suspend fun changeEmail(challengeId: UUID, code: String): Boolean {
        val session = authOperation { apiClient.changeEmail(challengeId, asciiCode(code)) }
            ?: return false
        _state.update { it.copy(session = session) }
        show("邮箱已修改。")
        return true
    }

    fun logout() {
        viewModelScope.launch {
            _state.update { it.copy(busy = true) }
            try {
                apiClient.logout()
            } catch (error: Exception) {
                if (error is CancellationException) throw error
                handle(error)
            } finally {
                clearSession()
            }
        }
    }

    fun logoutAll() {
        viewModelScope.launch {
            operation {
                apiClient.logoutAll()
                clearSession()
                show("所有设备均已退出登录。")
            }
        }
    }

    suspend fun deleteAccount(currentPassword: String): Boolean {
        val message = authOperation { apiClient.deleteAccount(currentPassword) } ?: return false
        clearSession()
        show(message)
        return true
    }

    fun refreshFiles() {
        if (_state.value.session == null) return
        val requestedPath = _state.value.currentPath
        val requestId = ++fileRequestId
        filesJob?.cancel()
        filesJob = viewModelScope.launch {
            _state.update { it.copy(loadingFiles = true) }
            try {
                val listing = apiClient.list(requestedPath)
                if (_state.value.currentPath == requestedPath) {
                    _state.update {
                        it.copy(
                            currentPath = listing.path,
                            entries = listing.entries,
                            selectedPaths = it.selectedPaths.intersect(
                                listing.entries.mapTo(mutableSetOf(), RemoteFileEntry::path),
                            ),
                        )
                    }
                }
            } catch (error: Exception) {
                if (error is CancellationException) throw error
                handle(error)
            } finally {
                if (fileRequestId == requestId) {
                    _state.update { it.copy(loadingFiles = false) }
                }
            }
        }
    }

    fun navigate(path: String) {
        _state.update {
            it.copy(
                currentPath = RemotePath.normalize(path),
                entries = emptyList(),
                selectedPaths = emptySet(),
                searchText = "",
            )
        }
        refreshFiles()
    }

    fun open(entry: RemoteFileEntry) {
        when {
            entry.isDirectory -> navigate(entry.path)
            entry.canPreviewMedia -> {
                selectOnly(entry)
                preparePreview(entry)
            }
            else -> selectOnly(entry)
        }
    }

    fun create(name: String, directory: Boolean) {
        viewModelScope.launch {
            operation {
                val path = RemotePath.join(_state.value.currentPath, name)
                val message = if (directory) {
                    apiClient.createDirectory(path)
                } else {
                    apiClient.createFile(path)
                }
                show(message)
                refreshFiles()
            }
        }
    }

    fun transferSelected(destination: String, copy: Boolean, overwrite: Boolean) {
        val selected = _state.value.selectedEntries
        if (selected.isEmpty()) return
        viewModelScope.launch {
            operation {
                val normalized = RemotePath.normalize(destination)
                require(normalized.isNotEmpty() || selected.size > 1) { "目标路径不能为空。" }
                if (selected.size == 1) {
                    val source = selected.single()
                    if (copy) {
                        apiClient.copy(source.path, normalized, overwrite)
                    } else {
                        apiClient.move(source.path, normalized, overwrite)
                    }
                } else {
                    val failures = mutableListOf<String>()
                    selected.forEach { source ->
                        try {
                            val target = RemotePath.join(normalized, source.name)
                            if (copy) {
                                apiClient.copy(source.path, target, overwrite)
                            } else {
                                apiClient.move(source.path, target, overwrite)
                            }
                        } catch (error: Exception) {
                            if (error is CancellationException ||
                                error is ApiException.Unauthorized ||
                                error is ApiException.NoSession
                            ) {
                                throw error
                            }
                            failures += source.name
                        }
                    }
                    clearSelection()
                    refreshFiles()
                    check(failures.isEmpty()) {
                        "批量${if (copy) "复制" else "移动"}未全部完成：${failures.take(3).joinToString("、")}"
                    }
                }
                if (selected.size == 1) {
                    clearSelection()
                    refreshFiles()
                }
                show("已${if (copy) "复制" else "移动"} ${selected.size} 个项目。")
            }
        }
    }

    fun deleteSelected() {
        val selected = _state.value.selectedEntries
        if (selected.isEmpty()) return
        viewModelScope.launch {
            operation {
                val failures = mutableListOf<String>()
                selected.forEach { entry ->
                    try {
                        apiClient.delete(entry.path, recursive = entry.isDirectory)
                    } catch (error: Exception) {
                        if (error is CancellationException ||
                            error is ApiException.Unauthorized ||
                            error is ApiException.NoSession
                        ) {
                            throw error
                        }
                        failures += entry.name
                    }
                }
                clearSelection()
                refreshFiles()
                check(failures.isEmpty()) {
                    "批量删除未全部完成：${failures.take(3).joinToString("、")}"
                }
                show("已删除 ${selected.size} 个项目。")
            }
        }
    }

    suspend fun loadSelectedText(): TextContent? {
        val entry = _state.value.selectedEntry ?: return null
        return authOperation { apiClient.readText(entry.path) }
    }

    fun saveText(path: String, content: String) {
        viewModelScope.launch {
            operation {
                apiClient.saveText(path, content)
                show("文本已保存。")
                refreshFiles()
            }
        }
    }

    suspend fun loadBinaryChunk(path: String, offset: Long): BinaryChunk? =
        authOperation { apiClient.readBinaryChunk(path, offset) }

    suspend fun saveBinaryChunk(chunk: BinaryChunk, bytes: ByteArray): BinaryChunk? =
        authOperation {
            val saved = apiClient.saveBinaryChunk(chunk, bytes)
            show("十六进制分页已保存。")
            saved
        }

    fun preparePreview(entry: RemoteFileEntry) {
        if (!entry.canPreviewMedia || _state.value.preparingPreview) return

        // Audio/video use authenticated HTTP Range streaming, so playback can begin without
        // waiting for a complete multi-gigabyte cache download.
        if (!entry.isPreviewableImage) {
            closePreview()
            _state.update { it.copy(preparedPreview = PreparedMediaPreview(entry = entry)) }
            return
        }
        if (entry.size > MAX_PREVIEW_BYTES) {
            show("媒体文件超过 8 GiB 预览上限，请下载后使用系统应用打开。")
            return
        }
        val cacheRoot = getApplication<Application>().cacheDir
        val requiredSpace = entry.size.coerceAtLeast(0).coerceAtMost(MAX_PREVIEW_BYTES) +
            PREVIEW_SPACE_RESERVE_BYTES
        if (cacheRoot.usableSpace < requiredSpace) {
            show("设备缓存空间不足，请释放空间后重试或直接下载文件。")
            return
        }
        viewModelScope.launch {
            closePreview()
            _state.update { it.copy(preparingPreview = true) }
            val previewRoot = File(cacheRoot, PREVIEW_CACHE_DIRECTORY)
            val suffix = entry.extension.takeIf { it.isNotEmpty() }?.let { ".$it" }.orEmpty()
            val destination = File(previewRoot, "${UUID.randomUUID()}$suffix")
            val transferId = beginActiveTransfer(
                fileName = entry.name,
                direction = TransferDirection.Download,
                totalBytes = entry.size,
            )
            val estimator = TransferRateEstimator()
            try {
                val byteCount = apiClient.downloadToFile(destination, entry.path) { sample ->
                    updateActiveTransfer(transferId, estimator, sample)
                }
                recordTransfer(
                    entry.name,
                    entry.path,
                    byteCount,
                    TransferDirection.Download,
                    true,
                )
                _state.update {
                    it.copy(
                        preparedPreview = PreparedMediaPreview(
                            entry = entry,
                            localPath = destination.absolutePath,
                        ),
                    )
                }
            } catch (error: Exception) {
                if (error is CancellationException) throw error
                destination.delete()
                recordTransfer(entry.name, entry.path, 0, TransferDirection.Download, false)
                handle(error)
            } finally {
                finishActiveTransfer(transferId)
                _state.update { it.copy(preparingPreview = false) }
            }
        }
    }

    fun closePreview() {
        val stalePath = _state.value.preparedPreview?.localPath
        _state.update { it.copy(preparedPreview = null) }
        if (stalePath != null) {
            viewModelScope.launch(Dispatchers.IO) { File(stalePath).delete() }
        }
    }

    /** Creates isolated Media3 data sources while sharing the client's connection/token state. */
    fun mediaDataSourceFactory(remotePath: String): NasMediaDataSource.Factory =
        NasMediaDataSource.Factory(apiClient, remotePath)

    fun describeUploads(uris: List<Uri>): List<PendingUpload> =
        uris.mapNotNull { uri ->
            runCatching {
                contentResolver.query(
                    uri,
                    arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                    null,
                    null,
                    null,
                )?.use { cursor ->
                    if (!cursor.moveToFirst()) return@use null
                    PendingUpload(
                        uri = uri.toString(),
                        displayName = cursor.getString(0),
                        size = if (cursor.isNull(1)) null else cursor.getLong(1),
                    )
                }
            }.getOrNull()
        }

    fun upload(items: List<PendingUpload>, unzip: Boolean, overwrite: Boolean) {
        if (items.isEmpty()) return
        viewModelScope.launch {
            _state.update { it.copy(busy = true) }
            val semaphore = Semaphore(UPLOAD_CONCURRENCY)
            supervisorScope {
                items.map { item ->
                    async {
                        semaphore.withPermit {
                            uploadOne(item, unzip, overwrite)
                        }
                    }
                }.awaitAll()
            }
            _state.update { it.copy(busy = false) }
            refreshFiles()
        }
    }

    fun downloadSelected(destination: Uri) {
        val entry = _state.value.selectedEntry ?: return
        viewModelScope.launch {
            downloadOne(entry, destination)
            clearSelection()
        }
    }

    /** 将多个项目并发下载到用户通过 Storage Access Framework 授权的目录。 */
    fun downloadSelectedToDirectory(directory: Uri) {
        val selected = _state.value.selectedEntries
        if (selected.isEmpty()) return
        viewModelScope.launch {
            val semaphore = Semaphore(DOWNLOAD_CONCURRENCY)
            supervisorScope {
                selected.map { entry ->
                    async {
                        semaphore.withPermit {
                            val destination = createDownloadDocument(directory, entry)
                            if (destination != null) {
                                downloadOne(entry, destination)
                            } else {
                                recordTransfer(
                                    entry.name,
                                    entry.path,
                                    0,
                                    TransferDirection.Download,
                                    false,
                                )
                            }
                        }
                    }
                }.awaitAll()
            }
            clearSelection()
            show("${selected.size} 个下载任务已完成。")
        }
    }

    private suspend fun createDownloadDocument(
        directory: Uri,
        entry: RemoteFileEntry,
    ): Uri? = withContext(Dispatchers.IO) {
        try {
            val parent = DocumentsContract.buildDocumentUriUsingTree(
                directory,
                DocumentsContract.getTreeDocumentId(directory),
            )
            DocumentsContract.createDocument(
                contentResolver,
                parent,
                if (entry.isDirectory) "application/zip" else "application/octet-stream",
                if (entry.isDirectory) "${entry.name}.zip" else entry.name,
            )
        } catch (error: Exception) {
            if (error is CancellationException) throw error
            handle(error)
            null
        }
    }

    private suspend fun downloadOne(entry: RemoteFileEntry, destination: Uri) {
        val transferId = beginActiveTransfer(
            fileName = entry.name,
            direction = TransferDirection.Download,
            totalBytes = entry.size.takeUnless { entry.isDirectory },
        )
        val rateEstimator = TransferRateEstimator()
        try {
            val byteCount = apiClient.download(
                contentResolver,
                destination,
                entry.path,
            ) { sample -> updateActiveTransfer(transferId, rateEstimator, sample) }
            recordTransfer(entry.name, entry.path, byteCount, TransferDirection.Download, true)
        } catch (error: Exception) {
            if (error is CancellationException) throw error
            recordTransfer(entry.name, entry.path, 0, TransferDirection.Download, false)
            handle(error)
        } finally {
            finishActiveTransfer(transferId)
        }
    }

    fun clearTransfers() {
        viewModelScope.launch { preferencesRepository.clearTransfers() }
    }

    private suspend fun uploadOne(item: PendingUpload, unzip: Boolean, overwrite: Boolean) {
        val remotePath = runCatching {
            RemotePath.join(_state.value.currentPath, item.displayName)
        }.getOrElse {
            show(it.message ?: "文件名无效。")
            return
        }
        val transferId = UUID.randomUUID()
        val rateEstimator = TransferRateEstimator()
        val uploadPath = if (unzip) _state.value.currentPath else remotePath
        beginActiveTransfer(
            id = transferId,
            fileName = item.displayName,
            direction = TransferDirection.Upload,
            totalBytes = item.size,
        )
        try {
            val result = apiClient.upload(
                contentResolver,
                item.uri.toUri(),
                uploadPath,
                overwrite,
                unzip,
            ) { sample ->
                updateActiveTransfer(transferId, rateEstimator, sample)
            }
            recordTransfer(
                item.displayName,
                result.path,
                result.size,
                TransferDirection.Upload,
                true,
            )
            show("上传完成：${item.displayName}")
        } catch (error: Exception) {
            if (error is CancellationException) throw error
            recordTransfer(
                item.displayName,
                uploadPath,
                item.size ?: 0,
                TransferDirection.Upload,
                false,
            )
            handle(error)
        } finally {
            finishActiveTransfer(transferId)
        }
    }

    private fun beginActiveTransfer(
        id: UUID = UUID.randomUUID(),
        fileName: String,
        direction: TransferDirection,
        totalBytes: Long?,
    ): UUID {
        _state.update {
            it.copy(
                activeTransfers = it.activeTransfers + (
                    id to ActiveTransfer(
                        id = id,
                        fileName = fileName,
                        direction = direction,
                        bytesTransferred = 0,
                        totalBytes = totalBytes?.takeIf { value -> value > 0 },
                        currentBytesPerSecond = 0,
                        averageBytesPerSecond = 0,
                    )
                ),
            )
        }
        return id
    }

    private fun updateActiveTransfer(
        id: UUID,
        estimator: TransferRateEstimator,
        sample: TransferProgressSample,
    ) {
        val rates = estimator.sample(sample.bytesTransferred, sample.elapsedNanos)
        _state.update { current ->
            val active = current.activeTransfers[id] ?: return@update current
            current.copy(
                activeTransfers = current.activeTransfers + (
                    id to active.copy(
                        bytesTransferred = sample.bytesTransferred,
                        totalBytes = sample.totalBytes ?: active.totalBytes,
                        currentBytesPerSecond = rates.currentBytesPerSecond,
                        averageBytesPerSecond = rates.averageBytesPerSecond,
                    )
                ),
            )
        }
    }

    private fun finishActiveTransfer(id: UUID) {
        _state.update { it.copy(activeTransfers = it.activeTransfers - id) }
    }

    private suspend fun recordTransfer(
        fileName: String,
        remotePath: String,
        byteCount: Long,
        direction: TransferDirection,
        succeeded: Boolean,
    ) {
        preferencesRepository.addTransfer(
            TransferRecord(
                fileName = fileName,
                remotePath = remotePath,
                byteCount = byteCount.coerceAtLeast(0),
                completedAt = Instant.now(),
                direction = direction,
                succeeded = succeeded,
            ),
        )
    }

    private suspend fun applyPreferences(preferences: AppPreferences) {
        val parsedAddress = runCatching { ServerAddress.parse(preferences.serverAddress) }
            .getOrElse { ServerAddress.parse(ServerAddress.DEFAULT) }
        val isNewAddress = configuredAddress != parsedAddress.displayValue
        if (isNewAddress) {
            apiClient.configure(parsedAddress)
            configuredAddress = parsedAddress.displayValue
        }
        val restored = if (!_state.value.bootstrapped || isNewAddress) {
            apiClient.restoreSession()
        } else {
            _state.value.session
        }
        val shouldRefresh = !_state.value.bootstrapped && restored != null
        _state.update {
            it.copy(
                bootstrapped = true,
                theme = preferences.theme,
                serverAddress = parsedAddress.displayValue,
                usesUnencryptedHttp = parsedAddress.usesUnencryptedHttp,
                session = restored,
                transfers = preferences.transfers,
            )
        }
        if (shouldRefresh) refreshFiles()
    }

    private suspend fun <T> authOperation(block: suspend () -> T): T? {
        _state.update { it.copy(busy = true) }
        return try {
            block()
        } catch (error: Exception) {
            if (error is CancellationException) throw error
            handle(error)
            null
        } finally {
            _state.update { it.copy(busy = false) }
        }
    }

    private suspend fun operation(block: suspend () -> Unit): Result<Unit> {
        _state.update { it.copy(busy = true) }
        return try {
            block()
            Result.success(Unit)
        } catch (error: Exception) {
            if (error is CancellationException) throw error
            handle(error)
            Result.failure(error)
        } finally {
            _state.update { state -> state.copy(busy = false) }
        }
    }

    private fun finishAuthentication(session: SessionCredential) {
        _state.update {
            it.copy(
                session = session,
                currentPath = "",
                entries = emptyList(),
                selectedPaths = emptySet(),
            )
        }
        refreshFiles()
    }

    private fun clearSession() {
        filesJob?.cancel()
        _state.value.preparedPreview?.localPath?.let(::File)?.delete()
        _state.update {
            it.copy(
                session = null,
                entries = emptyList(),
                currentPath = "",
                selectedPaths = emptySet(),
                busy = false,
                activeTransfers = emptyMap(),
                preparedPreview = null,
                preparingPreview = false,
            )
        }
    }

    override fun onCleared() {
        _state.value.preparedPreview?.localPath?.let(::File)?.delete()
        super.onCleared()
    }

    private fun handle(error: Throwable) {
        if (BuildConfig.DEBUG) {
            Log.e(LOG_TAG, "Operation failed", error)
        }
        if (error is ApiException.Unauthorized || error is ApiException.NoSession) {
            clearSession()
        }
        show(error.message ?: "操作失败。")
    }

    private fun show(message: String) {
        _messages.tryEmit(message)
    }

    private fun normalizeEmail(value: String): String = value.trim().lowercase()

    private fun asciiCode(value: String): String =
        value.filter { it in '0'..'9' }.take(6)

    private companion object {
        const val LOG_TAG = "NasClientAndroid"
        const val UPLOAD_CONCURRENCY = 3
        const val DOWNLOAD_CONCURRENCY = 3
        const val PREVIEW_CACHE_DIRECTORY = "media-preview"
        const val MAX_PREVIEW_BYTES = 8L * 1024L * 1024L * 1024L
        const val PREVIEW_SPACE_RESERVE_BYTES = 128L * 1024L * 1024L
    }
}
