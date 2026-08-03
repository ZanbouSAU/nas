package com.example.nasclientandroid.data

import java.time.Instant
import java.util.UUID

data class SessionCredential(
    val accessToken: String,
    val refreshToken: String,
    val expiresAt: Instant,
    val email: String,
)

data class Challenge(
    val challengeId: UUID,
    val expiresAt: Instant,
    val resendAfterSeconds: Long,
    val message: String,
)

data class RemoteFileEntry(
    val name: String,
    val path: String,
    val isDirectory: Boolean,
    val size: Long,
    val modifiedAt: Instant,
) {
    val extension: String
        get() = name.substringAfterLast('.', missingDelimiterValue = "").lowercase()

    val isLikelyEditableText: Boolean
        get() = !isDirectory && extension in editableTextExtensions

    companion object {
        private val editableTextExtensions = setOf(
            "c", "cc", "conf", "cpp", "css", "csv", "env", "go", "h", "hpp",
            "html", "ini", "java", "js", "json", "kt", "log", "md", "mjs",
            "plist", "py", "rb", "rs", "sh", "sql", "swift", "toml", "ts",
            "tsx", "txt", "xml", "yaml", "yml",
        )

        private val imageExtensions = setOf(
            "avif", "bmp", "heic", "heif", "jpeg", "jpg", "png", "webp",
        )
        private val mediaExtensions = setOf(
            "aac", "ac3", "aif", "aiff", "eac3", "flac", "m4a", "m4v",
            "mov", "mp3", "mp4", "ogg", "opus", "wav", "webm",
        )
    }

    val isPreviewableImage: Boolean
        get() = !isDirectory && extension in imageExtensions

    val isPlayableMedia: Boolean
        get() = !isDirectory && extension in mediaExtensions

    val canPreviewMedia: Boolean
        get() = isPreviewableImage || isPlayableMedia
}

data class FileListing(
    val path: String,
    val entries: List<RemoteFileEntry>,
)

data class TextContent(
    val path: String,
    val content: String,
    val size: Long,
)

data class BinaryChunk(
    val path: String,
    val offset: Long,
    val fileSize: Long,
    val sha256: String,
    val bytes: ByteArray,
) {
    override fun equals(other: Any?): Boolean =
        other is BinaryChunk &&
            path == other.path &&
            offset == other.offset &&
            fileSize == other.fileSize &&
            sha256 == other.sha256 &&
            bytes.contentEquals(other.bytes)

    override fun hashCode(): Int =
        31 * (31 * (31 * (31 * path.hashCode() + offset.hashCode()) + fileSize.hashCode()) +
            sha256.hashCode()) + bytes.contentHashCode()
}

data class UploadResult(
    val path: String,
    val size: Long,
)

enum class TransferDirection {
    Upload,
    Download,
}

data class TransferRecord(
    val id: UUID = UUID.randomUUID(),
    val fileName: String,
    val remotePath: String,
    val byteCount: Long,
    val completedAt: Instant,
    val direction: TransferDirection,
    val succeeded: Boolean,
)

enum class ThemePreference {
    Light,
    Dark,
}

enum class BrowserSort {
    Name,
    Modified,
    Size,
}

enum class MainSection {
    Files,
    Transfers,
}

data class PendingDownload(
    val remotePath: String,
    val suggestedName: String,
)

data class PendingUpload(
    val uri: String,
    val displayName: String,
    val size: Long?,
)

data class PreparedMediaPreview(
    val id: UUID = UUID.randomUUID(),
    val entry: RemoteFileEntry,
    /** Images are decoded from this bounded private-cache file; audio/video stream remotely. */
    val localPath: String? = null,
)

/** 正在执行的单个传输的不可变 UI 快照；未知总大小时 [fraction] 为 null。 */
data class ActiveTransfer(
    val id: UUID,
    val fileName: String,
    val direction: TransferDirection,
    val bytesTransferred: Long,
    val totalBytes: Long?,
    val currentBytesPerSecond: Long,
    val averageBytesPerSecond: Long,
) {
    val fraction: Float?
        get() = totalBytes?.takeIf { it > 0 }
            ?.let { (bytesTransferred.toDouble() / it).coerceIn(0.0, 1.0).toFloat() }
}
