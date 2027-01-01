package com.doraemon.windsend.history

import com.doraemon.windsend.runtime.RustRuntime
import java.io.File
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.UUID

data class PreparedTextPayload(
    val charCount: Int,
    val byteSize: Long,
    val preview: String,
    val inlineText: String?,
    val payloadFileName: String?,
    val searchText: String,
)

/**
 * Keeps SQLite rows strictly below Android's 2 MiB `CursorWindow` ceiling by storing small text
 * payloads inline (`<= 64 KiB` UTF-8) and spilling larger clipboard/text records to app-private
 * UTF-8 files under [spillDir].
 */
class HistoryTextSpillStore(
    private val spillDir: File,
    private val inlineMaxBytes: Int = DEFAULT_INLINE_MAX_BYTES,
    private val maxStoredBytes: Int = DEFAULT_MAX_STORED_BYTES,
    private val previewMaxChars: Int = DEFAULT_PREVIEW_MAX_CHARS,
    private val searchMaxChars: Int = DEFAULT_SEARCH_MAX_CHARS,
) {
    fun prepareForStorage(
        rawText: String,
        peerDeviceName: String,
    ): PreparedTextPayload {
        val rawBytes = rawText.toByteArray(StandardCharsets.UTF_8)
        val limits = intArrayOf(inlineMaxBytes, maxStoredBytes, previewMaxChars, searchMaxChars)
        check(RustRuntime.historyText(rawBytes, limits))
        val inline = limits[0] < 0
        val snippet = rawText.take(limits[2])
        return PreparedTextPayload(
            charCount = rawText.length,
            byteSize = rawBytes.size.toLong(),
            preview = rawText.take(limits[1]),
            inlineText = if (inline) rawText else null,
            payloadFileName = if (inline) null else writeSpillFile(rawText.take(limits[0])),
            searchText = if (peerDeviceName.isBlank()) snippet else "$peerDeviceName\n$snippet",
        )
    }

    fun readSpilledText(fileName: String?): String? {
        val target = resolveSafeFile(fileName) ?: return null
        if (!target.isFile) return null
        return runCatching { target.readText(StandardCharsets.UTF_8) }.getOrNull()
    }

    fun deleteSpilledFile(fileName: String?): Boolean {
        val target = resolveSafeFile(fileName) ?: return false
        return runCatching { target.isFile && target.delete() }.getOrDefault(false)
    }

    fun deleteSpilledFiles(fileNames: Iterable<String>): Int {
        var removed = 0
        for (name in fileNames) {
            if (deleteSpilledFile(name)) {
                removed++
            }
        }
        return removed
    }

    fun deleteOrphanFiles(referencedFileNames: Set<String>): Int {
        if (!spillDir.isDirectory) return 0
        val children = spillDir.listFiles() ?: return 0
        var removed = 0
        for (file in children) {
            if (!file.isFile) continue
            if (RustRuntime.historyOrphan(file.name, file.name in referencedFileNames)) {
                if (runCatching { file.delete() }.getOrDefault(false)) {
                    removed++
                }
            }
        }
        return removed
    }

    private fun writeSpillFile(text: String): String? {
        return runCatching {
            if (!spillDir.exists()) {
                spillDir.mkdirs()
            }
            val fileName = "$SPILL_FILE_PREFIX${UUID.randomUUID()}$SPILL_FILE_SUFFIX"
            val tmpFile = File(spillDir, "$fileName$SPILL_TMP_SUFFIX")
            val targetFile = File(spillDir, fileName)
            tmpFile.writeText(text, StandardCharsets.UTF_8)
            runCatching {
                Files.move(
                    tmpFile.toPath(),
                    targetFile.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
            }.recoverCatching {
                Files.move(
                    tmpFile.toPath(),
                    targetFile.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                )
            }.getOrThrow()
            fileName
        }.getOrNull()
    }

    private fun resolveSafeFile(fileName: String?): File? {
        if (fileName.isNullOrBlank()) return null
        if (fileName.contains('/') || fileName.contains('\\') || fileName.contains("..")) {
            return null
        }
        return File(spillDir, fileName)
    }

    companion object {
        const val DEFAULT_INLINE_MAX_BYTES: Int = 64 * 1024
        const val DEFAULT_MAX_STORED_BYTES: Int = 4 * 1024 * 1024
        const val DEFAULT_PREVIEW_MAX_CHARS: Int = 500
        const val DEFAULT_SEARCH_MAX_CHARS: Int = 4_096

        private const val SPILL_FILE_PREFIX: String = "text-"
        private const val SPILL_FILE_SUFFIX: String = ".txt"
        private const val SPILL_TMP_SUFFIX: String = ".tmp"

        /**
         * Truncates [text] cleanly on Unicode code-point boundaries so UTF-8 byte length never
         * exceeds [maxBytes].
         */
        internal fun truncateToUtf8Bytes(text: String, maxBytes: Int): String {
            val limits = intArrayOf(0, maxBytes, 0, 0)
            check(RustRuntime.historyText(text.encodeToByteArray(), limits))
            return text.take(limits[0].coerceAtLeast(0))
        }
    }
}
