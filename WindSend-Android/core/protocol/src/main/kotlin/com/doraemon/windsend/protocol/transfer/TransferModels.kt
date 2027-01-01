package com.doraemon.windsend.protocol.transfer

import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.UploadOperationInfo
import com.doraemon.windsend.protocol.io.PositionedByteSource

enum class UploadReadMode(
    val wireTag: String,
    val isZeroCopy: Boolean,
) {
    FILE_CHANNEL("file_channel", isZeroCopy = true),
    SEQUENTIAL_STREAM("sequential_stream", isZeroCopy = true),
    MEMORY("memory", isZeroCopy = true),
    TEMP_SPOOL("temp_spool", isZeroCopy = false),
}

/**
 * Lightweight descriptor for a single file scheduled for upload.
 *
 * Keeping [openSource] lazy avoids Android FD exhaustion (`EMFILE`) when resolving large folders
 * and allows [com.doraemon.windsend.protocol.device.DeviceActionExecutor] to re-open entries on a
 * single LAN-rediscovery retry without holding open descriptors or consuming one-shot streams.
 */
data class UploadSourceEntry(
    val relativePath: String,
    val displayName: String,
    val sizeBytes: Long,
    val readMode: UploadReadMode,
    val openSource: () -> PositionedByteSource,
) {
    init {
        require(relativePath.isNotBlank()) { "relativePath must not be blank" }
        require(displayName.isNotBlank()) { "displayName must not be blank" }
        require(sizeBytes >= 0L) { "sizeBytes must be non-negative, got $sizeBytes" }
    }
}

data class UploadPlan(
    val files: List<UploadSourceEntry>,
    val emptyDirs: List<String> = emptyList(),
) {
    val totalBytes: Long = files.sumOf { it.sizeBytes }
    val totalFiles: Int = files.size
    val zeroCopyFileCount: Int = files.count { it.readMode.isZeroCopy }
    val spoolFallbackFileCount: Int = files.count { !it.readMode.isZeroCopy }
    val isEmpty: Boolean = files.isEmpty() && emptyDirs.isEmpty()

    fun toOperationInfo(): UploadOperationInfo {
        // Omit uploadPaths: windSend-rs never consumes it (Option<HashMap<String, PathInfo>>) and
        // serializing every nested path adds multi-megabyte JSON overhead on large folder uploads.
        return UploadOperationInfo(
            filesSizeInThisOp = totalBytes,
            filesCountInThisOp = files.size,
            uploadPaths = null,
            emptyDirs = emptyDirs.ifEmpty { null },
        )
    }
}

data class TransferProgressSnapshot(
    val transferredBytes: Long,
    val totalBytes: Long,
    val completedFiles: Int,
    val totalFiles: Int,
    val currentFileName: String,
    val bytesPerSecond: Long,
    val activeConnections: Int,
) {
    val fraction: Float
        get() = RustProtocol.fraction(transferredBytes, totalBytes, completedFiles, totalFiles)
}

data class UploadResult(
    val opId: Long,
    val fileCount: Int,
    val emptyDirCount: Int,
    val totalBytes: Long,
    val elapsedMs: Long,
    val averageBytesPerSecond: Long,
    val peakConnections: Int,
    val reusedSessions: Int,
    val connectionMode: ConnectionMode,
    val allZeroCopy: Boolean,
)

/**
 * Normalizes filenames and relative upload paths into safe POSIX-style segments compatible with
 * `windSend-rs`'s `NormalizePath` across Windows, macOS, and Linux desktops.
 */
object TransferPathSanitizer {
    const val DEFAULT_FILE_NAME: String = "untitled"

    fun sanitizeFileName(raw: String?, fallback: String = DEFAULT_FILE_NAME): String =
        RustProtocol.path(1, raw.orEmpty().encodeToByteArray()).decodeToString().ifEmpty { fallback }

    fun joinRelativePath(vararg segments: String): String =
        RustProtocol.path(2, segments.joinToString("/").encodeToByteArray()).decodeToString()

    fun extractRemoteBaseName(rawRemotePath: String, fallback: String = DEFAULT_FILE_NAME): String =
        RustProtocol.path(3, rawRemotePath.encodeToByteArray()).decodeToString().ifEmpty { fallback }

    fun isImageFileName(name: String): Boolean = RustProtocol.media(name.encodeToByteArray()) == 1

    fun isVideoFileName(name: String): Boolean = RustProtocol.media(name.encodeToByteArray()) == 2
}
