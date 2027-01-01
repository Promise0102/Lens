package com.doraemon.windsend.ui.history

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import android.content.Context
import android.content.res.Resources
import android.net.Uri
import androidx.annotation.StringRes
import androidx.core.net.toUri
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.feedback.copyMessage
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.HistoryTextContent
import com.doraemon.windsend.history.HistoryUriAccess
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.history.TransferHistoryRepository
import com.doraemon.windsend.platform.FileActionLauncher
import com.doraemon.windsend.platform.OperationFailure
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.transfer.SavedDownloadItem
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.transfer.DownloadClipboardResult
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.feedback.toActionFeedback
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Coordinates user-triggered history item operations (open, share, copy, resend, and fullscreen
 * image actions) while routing feedback to either the main feedback bar or the active modal window.
 */
internal class HistoryActionCoordinator(
    private val context: Context,
    private val resources: Resources,
    private val scope: CoroutineScope,
    private val repository: TransferHistoryRepository,
    private val settings: AppUiSettings,
    private val nextDiagnosticOpId: () -> String,
    private val onRecordActionFailure: (deviceId: String, opId: String, err: Throwable) -> Unit,
    private val onCopyDownload: suspend (String, SavedDownloadItem) -> DownloadClipboardResult?,
    private val onCopyText: (text: String, opId: String) -> Boolean,
    private val onCopyImage: suspend (uri: Uri, fileName: String, mimeType: String) -> Boolean,
    private val onSendTextToDevice: suspend (deviceId: String, text: String) -> Unit,
    private val onUploadFilesToDevice: (deviceId: String, uris: List<Uri>, uriAccess: HistoryUriAccess) -> Unit,
    private val onPostFeedback: (ActionFeedback) -> Unit,
    private val clipboard: HistoryClipboard,
    private val onOpenImagePreview: (TransferHistoryEntry, HistoryFileItem) -> Unit,
    private val onOpenEntryDetail: (TransferHistoryEntry) -> Unit,
) {
    fun deleteEntry(entry: TransferHistoryEntry) {
        runDeletion(R.string.history_delete_failed, { repository.deleteEntry(entry.id) }) { deleted ->
            if (!deleted) {
                onPostFeedback(ActionFeedback(0L, resources.getString(R.string.history_result_missing), isError = true))
            }
        }
    }

    fun clearHistory(includePinned: Boolean) {
        runDeletion(R.string.history_clear_failed, { repository.clearHistory(includePinned) }) { count ->
            onPostFeedback(ActionFeedback(0L, resources.getQuantityString(R.plurals.history_clear_result, count, count)))
        }
    }

    private fun <T> runDeletion(@StringRes failureMessage: Int, delete: suspend () -> T, onSuccess: (T) -> Unit) {
        val opId = nextDiagnosticOpId()
        scope.launch(DiagnosticOperationContext(opId)) {
            val result = try {
                delete()
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (_: Exception) {
                onPostFeedback(
                    ActionFeedback(0L, resources.getString(failureMessage), isError = true, diagnosticOpId = opId),
                )
                return@launch
            }
            onSuccess(result)
        }
    }

    fun openFileItem(
        entry: TransferHistoryEntry,
        item: HistoryFileItem,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        when (RustUi.page(42, intArrayOf(item.isDirectory.bit(), item.isImage.bit()))[0]) {
            1 -> onOpenImagePreview(entry, item)
            2 -> openExternalFile(item, reportFeedback)
        }
    }

    fun openExternalFile(
        item: HistoryFileItem,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        scope.launch {
            val resolved = resolveReadableUri(item, reportFeedback) ?: return@launch
            if (!FileActionLauncher.openFile(context, resolved.uri, resolved.mimeType)) {
                reportFeedback(resources.getString(R.string.feedback_open_failed), true)
            }
        }
    }

    suspend fun copyDownload(
        target: HistoryDownloadCopy,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        val result = clipboard.copyDownload(target, onCopyDownload) ?: return
        reportFeedback(result.copyMessage(resources, target.item), !result.copied)
    }

    fun copyPreviewImage(
        preview: HistoryInteraction.Preview,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        val item = preview.file
        scope.launch {
            val result = clipboard.copyImage(preview.entry) {
                val resolved = resolveReadableUri(item, reportFeedback) ?: return@copyImage HistoryCopyResult.SOURCE_UNAVAILABLE
                val written = withContext(Dispatchers.IO) { onCopyImage(resolved.uri, item.name, resolved.mimeType) }
                if (written) HistoryCopyResult.WRITTEN else HistoryCopyResult.FAILED
            }
            if (result == HistoryCopyResult.SOURCE_UNAVAILABLE) return@launch
            val copied = result == HistoryCopyResult.WRITTEN
            reportFeedback(
                resources.getString(
                    if (copied) R.string.history_copied_image else R.string.history_copy_image_failed,
                ),
                !copied,
            )
        }
    }

    fun sharePreviewImage(
        item: HistoryFileItem,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        scope.launch {
            val resolved = resolveReadableUri(item, reportFeedback) ?: return@launch
            val chooserTitle = resources.getString(R.string.feedback_share_chooser)
            if (!FileActionLauncher.shareFiles(context, listOf(resolved.uri), resolved.mimeType, chooserTitle)) {
                reportFeedback(resources.getString(R.string.feedback_share_failed), true)
            }
        }
    }

    fun openSavedFolder(
        entry: TransferHistoryEntry,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        if (!HistoryActionPolicy.supportsOpenSavedFolder(entry)) return
        val isImages = entry.filesPayload.imagesOnly
        val customTree = if (isImages) settings.imageSaveTreeUri else settings.fileSaveTreeUri
        if (!FileActionLauncher.openSavedDirectory(context, customTree, isImages)) {
            reportFeedback(resources.getString(R.string.feedback_open_failed), true)
        }
    }

    private suspend fun loadTextForAction(
        entry: TransferHistoryEntry,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ): HistoryTextContent.Complete? {
        val content = repository.loadTextContent(entry)
        val plan = RustUi.page(48, intArrayOf(
            (content is HistoryTextContent.Complete).bit(), (content is HistoryTextContent.Partial).bit(),
        ))
        val message = when (plan[0]) {
            0 -> return content as HistoryTextContent.Complete
            1 -> R.string.history_text_partial_action
            else -> R.string.history_text_unavailable
        }
        reportFeedback(resources.getString(message), true)
        return null
    }

    fun copyText(
        entry: TransferHistoryEntry,
        content: HistoryTextContent.Readable,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        val copied = clipboard.copyText(entry, content, onCopyText)
        val message = if (copied) R.string.history_copied_text else R.string.history_copy_text_failed
        reportFeedback(resources.getString(message), !copied)
    }

    fun performPrimaryAction(
        entry: TransferHistoryEntry,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        val item = entry.filesPayload.firstItem
        val command = RustUi.page(
            42, intArrayOf(
                entry.contentType.dbValue, (item != null).bit(), (item?.hasUsableUri == true).bit(),
                HistoryActionPolicy.supportsOpenSavedFolder(entry).bit(),
            ),
        )
        when (command[0]) {
            1 -> scope.launch {
                val content = loadTextForAction(entry, reportFeedback) ?: return@launch
                copyText(entry, content, reportFeedback)
            }
            2 -> openFileItem(entry, checkNotNull(item), reportFeedback)
            3 -> onOpenImagePreview(entry, checkNotNull(item))
            4 -> openSavedFolder(entry, reportFeedback)
            5 -> onOpenEntryDetail(entry)
            else -> reportFeedback(resources.getString(R.string.history_file_unavailable), true)
        }
    }

    private fun delivery(entry: TransferHistoryEntry, resend: Boolean) =
        RustUi.page(43, intArrayOf(resend.bit(), entry.contentType.dbValue, -1, 0))[0]

    private class FileDelivery(val command: Int, val files: List<HistoryFileItem>)

    private suspend fun readableFiles(entry: TransferHistoryEntry, resend: Boolean): FileDelivery {
        val items = entry.filesPayload.items
        val state = IntArray(2 + items.size)
        state[0] = resend.bit()
        items.forEachIndexed { i, file ->
            state[2 + i] = file.isDirectory.bit() or ((file.locationUri != null).bit() shl 1)
        }
        val probes = RustUi.page(47, state)
        for (i in 1 until probes.size) {
            val index = probes[i]
            val item = items[index]
            if (HistoryThumbnailLoader.isUriReadable(context, item.locationUri)) {
                state[2 + index] = state[2 + index] or 4 or (item.isImage.bit() shl 3) or
                    ((item.uriAccess == HistoryUriAccess.PERSISTENT).bit() shl 4)
            }
        }
        state[1] = 1
        val result = RustUi.page(47, state)
        return FileDelivery(result[0], List(result.size - 1) { items[result[it + 1]] })
    }

    fun shareEntry(
        entry: TransferHistoryEntry,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        val chooserTitle = resources.getString(R.string.feedback_share_chooser)
        if (delivery(entry, resend = false) == 1) {
            scope.launch {
                val content = loadTextForAction(entry, reportFeedback) ?: return@launch
                if (!FileActionLauncher.shareText(context, content.text, chooserTitle)) {
                    reportFeedback(resources.getString(R.string.feedback_share_failed), true)
                }
            }
            return
        }
        scope.launch {
            val batch = readableFiles(entry, resend = false)
            val accessible = batch.files
            val mime = when (batch.command) {
                3 -> accessible.first().mimeType ?: FileActionLauncher.mimeTypeForFileName(accessible.first().name)
                4 -> "image/*"
                5 -> "*/*"
                else -> {
                    reportFeedback(resources.getString(R.string.history_share_no_files), true)
                    return@launch
                }
            }
            val uris = accessible.mapNotNull { it.locationUri?.toUri() }
            if (!FileActionLauncher.shareFiles(context, uris, mime, chooserTitle)) {
                reportFeedback(resources.getString(R.string.feedback_share_failed), true)
            }
        }
    }

    fun resendToDevice(
        entry: TransferHistoryEntry,
        targetDevice: DeviceProfile,
        postScreenFeedback: (message: String, isError: Boolean) -> Unit,
    ) {
        if (delivery(entry, resend = true) == 1) {
            val opId = nextDiagnosticOpId()
            scope.launch(DiagnosticOperationContext(opId)) {
                val content = loadTextForAction(entry, postScreenFeedback) ?: return@launch
                try {
                    onSendTextToDevice(targetDevice.id, content.text)
                    postScreenFeedback(resources.getString(R.string.history_resend_sent, targetDevice.name), false)
                } catch (err: CancellationException) {
                    throw err
                } catch (err: Throwable) {
                    if (RustUi.page(48, intArrayOf((err is ProtocolException).bit()))[0] != 0) {
                        onRecordActionFailure(targetDevice.id, opId, err)
                    }
                    onPostFeedback(OperationFailure.from(err).toActionFeedback(resources, opId))
                }
            }
            return
        }
        scope.launch {
            val batch = readableFiles(entry, resend = true)
            val accessible = batch.files
            val access = when (batch.command) {
                6 -> HistoryUriAccess.PERSISTENT
                7 -> HistoryUriAccess.TEMPORARY
                else -> {
                    postScreenFeedback(resources.getString(R.string.history_resend_files_unavailable), true)
                    return@launch
                }
            }
            val uris = accessible.mapNotNull { it.locationUri?.toUri() }
            // Post start hint before starting upload so a synchronous DEVICE_BUSY_LOCAL rejection
            // supersedes the start toast instead of being overwritten by it.
            postScreenFeedback(resources.getString(R.string.history_resend_upload_started, targetDevice.name), false)
            onUploadFilesToDevice(targetDevice.id, uris, access)
        }
    }

    private suspend fun resolveReadableUri(
        item: HistoryFileItem,
        reportFeedback: (message: String, isError: Boolean) -> Unit,
    ): ResolvedFileUri? {
        val uriString = item.locationUri
        if (!HistoryThumbnailLoader.isUriReadable(context, uriString) || uriString == null) {
            reportFeedback(resources.getString(R.string.history_file_unavailable), true)
            return null
        }
        val mime = item.mimeType ?: FileActionLauncher.mimeTypeForFileName(item.name)
        return ResolvedFileUri(uri = uriString.toUri(), mimeType = mime)
    }

    private data class ResolvedFileUri(
        val uri: Uri,
        val mimeType: String,
    )
}
