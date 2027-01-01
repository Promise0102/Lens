package com.doraemon.windsend.platform

import com.doraemon.windsend.runtime.RustRuntime

enum class ClipboardWriteResult {
    WRITTEN,
    NEWER_CLIP,
    UNVERIFIED_CLIP,
    FAILED,
}

sealed interface RemoteClip {
    data class Text(val value: String) : RemoteClip
    data class File(
        val uri: String,
        val mimeType: String,
        val displayName: String,
        val sizeBytes: Long,
    ) : RemoteClip
}

fun interface RemoteClipboard {
    suspend fun publish(clip: RemoteClip, requestedAtMillis: Long): ClipboardWriteResult
}

internal inline fun PrimaryClipMetadata.publishIfCurrent(
    requestedAtMillis: Long,
    write: () -> Boolean,
): ClipboardWriteResult {
    val current = (this as? PrimaryClipMetadata.Timestamped)?.timestampMillis
    when (RustRuntime.publication(this == PrimaryClipMetadata.Empty, current != null, current ?: 0L, requestedAtMillis)) {
        1 -> Unit
        2 -> return ClipboardWriteResult.NEWER_CLIP
        else -> return ClipboardWriteResult.UNVERIFIED_CLIP
    }
    return if (write()) ClipboardWriteResult.WRITTEN else ClipboardWriteResult.FAILED
}

internal suspend fun RemoteClip.publish(
    mirrorLimit: Long,
    write: suspend (RemoteClip) -> ClipboardWriteResult,
    mirror: suspend (RemoteClip.File) -> String?,
): ClipboardWriteResult {
    val direct = write(this)
    if (this !is RemoteClip.File || direct != ClipboardWriteResult.FAILED || sizeBytes > mirrorLimit) return direct

    // A provider may allow us to read a document but deny a delegated clipboard grant.
    // Mirroring may take time, so the local URI needs a fresh check under the original request.
    val localUri = mirror(this) ?: return ClipboardWriteResult.FAILED
    return write(copy(uri = localUri))
}
