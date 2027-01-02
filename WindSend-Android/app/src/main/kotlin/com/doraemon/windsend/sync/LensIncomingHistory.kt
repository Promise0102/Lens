package com.doraemon.windsend.sync

import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.HistoryFileOrigin
import com.doraemon.windsend.history.HistoryUriAccess
import com.doraemon.windsend.history.TransferHistoryRecorder
import com.doraemon.windsend.protocol.transfer.DownloadTargetBucket

/** One socket owns this counter. Only a successful storage commit consumes it.
 * Neither a filename collision nor an acknowledgement is a second transfer. */
internal class LensIncomingHistory(
    private val deviceId: String,
    private val deviceName: String,
    private val recorder: () -> TransferHistoryRecorder,
    private val nextOperationId: () -> String,
) {
    private var bytes = -1L
    private var mime = ""

    fun begin(mimeType: String) {
        bytes = 0L
        mime = mimeType
    }

    fun wrote(count: Int) {
        if (bytes >= 0) bytes += count
    }

    fun abort() {
        bytes = -1L
    }

    fun published(name: String, contentUri: () -> String?) {
        val size = bytes
        if (size < 0) return
        bytes = -1L
        // Legacy private fallback directories may not have a FileProvider mapping.
        // Keep the receipt without granting access or exposing a filesystem path.
        val uri = runCatching(contentUri).getOrNull()?.takeIf { it.startsWith("content://") }
        val item = HistoryFileItem(
            name = name,
            sizeBytes = size,
            mimeType = mime,
            locationUri = uri,
            uriAccess = if (uri == null) HistoryUriAccess.UNAVAILABLE else HistoryUriAccess.PERSISTENT,
            origin = HistoryFileOrigin.StandaloneDownload(DownloadTargetBucket.FILES),
        )
        // History is best effort. Its repository queues the actual write and
        // applies the same retention and change notifications as other transfers.
        runCatching {
            recorder().recordFileTransferAsync(
                direction = HistoryDirection.INCOMING,
                peerDeviceId = deviceId,
                peerDeviceName = deviceName,
                items = listOf(item),
                totalBytes = size,
                diagnosticOpId = nextOperationId(),
            )
        }
    }
}
