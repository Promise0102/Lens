package com.doraemon.windsend.ui.home

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryPageResult
import com.doraemon.windsend.history.HistoryQuery
import com.doraemon.windsend.history.HistoryRetentionPolicy
import com.doraemon.windsend.history.HistoryTabFilter
import com.doraemon.windsend.history.SqliteTransferHistoryStore
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.history.TransferHistoryRepository
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.transfer.TransferFormatting
import com.doraemon.windsend.ui.history.formatBatchSummary
import com.doraemon.windsend.ui.history.formatHistoryTime
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withContext
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import java.util.concurrent.TimeUnit

internal data class LensRecent(
    val opId: String,
    val name: String,
    val info: String,
    val time: String,
    val incoming: Boolean,
    val kind: String,
)

@Composable
internal fun rememberLensRecent(
    repository: TransferHistoryRepository,
    settings: AppUiSettings,
    visible: Boolean,
): List<LensRecent> {
    if (!visible) return emptyList()
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val context = LocalContext.current.applicationContext
    val resources = LocalResources.current
    val locale = resources.configuration.locales[0]
    val policy = HistoryRetentionPolicy(settings.historyMaxDays, settings.historyMaxCount)
    var recent by remember(repository, policy, locale) { mutableStateOf<List<LensRecent>>(emptyList()) }
    LaunchedEffect(repository, lifecycle, policy, locale) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            try {
                repository.changeVersion.collectLatest { version ->
                    recent = try {
                        withContext(Dispatchers.IO) {
                            // Do not create an empty history database on first launch. The first
                            // completed insert emits a new version even if this probe raced it.
                            if (version == 0L && !context.getDatabasePath(SqliteTransferHistoryStore.DATABASE_NAME).isFile) {
                                return@withContext emptyList()
                            }
                            loadLensRecent(policy, System.currentTimeMillis(), ZoneId.systemDefault(), repository::queryPage) {
                                when (it.contentType) {
                                    HistoryContentType.BATCH -> formatBatchSummary(resources, it.filesPayload)
                                    HistoryContentType.IMAGE -> resources.getString(R.string.history_type_image)
                                    else -> resources.getString(R.string.history_type_file)
                                }
                            }
                        }
                    } catch (cancel: CancellationException) {
                        throw cancel
                    } catch (_: Exception) {
                        // A failed read must not leave a deleted row on Home.
                        emptyList()
                    }
                }
            } finally {
                recent = emptyList()
            }
        }
    }
    return recent
}

private const val RECENT_COUNT = 2
private val newestFirst = compareByDescending<TransferHistoryEntry> { it.createdAtEpochMs }.thenByDescending { it.id }
private val datedTime = DateTimeFormatter.ofPattern("M/d HH:mm", Locale.ROOT)

/** History sorts pins before ordinary rows. Keep only the newest two candidates while
 * passing the pinned prefix, then stop after two ordinary rows in date order. */
internal suspend fun loadLensRecent(
    policy: HistoryRetentionPolicy,
    nowMs: Long,
    zone: ZoneId,
    read: suspend (HistoryQuery) -> HistoryPageResult,
    summary: (TransferHistoryEntry) -> String,
): List<LensRecent> {
    val cutoff = if (policy.sanitizedMaxDays == 0) Long.MIN_VALUE
        else nowMs - TimeUnit.DAYS.toMillis(policy.sanitizedMaxDays.toLong())
    val best = ArrayList<TransferHistoryEntry>(RECENT_COUNT + 1)
    var offset = 0
    var ordinary = 0
    pages@ while (true) {
        val page = read(HistoryQuery(tab = HistoryTabFilter.FILES, limit = if (offset == 0) RECENT_COUNT else 12, offset = offset))
        for (entry in page.items) {
            if (entry.contentType == HistoryContentType.TEXT || entry.filesPayload.isEmpty) continue
            if (!entry.isPinned) {
                if (entry.createdAtEpochMs < cutoff) break@pages
                ordinary++
            }
            best.add(entry)
            best.sortWith(newestFirst)
            if (best.size > RECENT_COUNT) best.removeAt(RECENT_COUNT)
            if (ordinary == RECENT_COUNT || (ordinary > 0 && ordinary == policy.sanitizedMaxCount)) break@pages
        }
        if (!page.hasMore || page.items.isEmpty()) break
        offset += page.items.size
    }
    val today = Instant.ofEpochMilli(nowMs).atZone(zone).toLocalDate()
    return best.map { entry ->
        val head = entry.filesPayload.firstItem
        val kind = when {
            entry.contentType == HistoryContentType.BATCH || head?.isDirectory == true -> "folder"
            entry.contentType == HistoryContentType.IMAGE || head?.mimeType?.startsWith("image/", true) == true -> "image"
            head?.extension == "pdf" || head?.mimeType.equals("application/pdf", true) -> "pdf"
            head?.extension in archiveExtensions -> "archive"
            else -> "file"
        }
        // Only the display basename may reach Home. Never resolve a URI, read a
        // thumbnail, or fall back to a text preview, a path or an internal device ID.
        val name = head?.name.orEmpty().substringAfterLast('/').substringAfterLast('\\').singleLine()
        val peer = entry.peerDeviceName.singleLine().takeUnless { it == entry.peerDeviceId || "://" in it }
        val size = TransferFormatting.formatBytes(entry.dataSizeBytes)
        val date = Instant.ofEpochMilli(entry.createdAtEpochMs).atZone(zone)
        LensRecent(
            opId = entry.diagnosticOpId.orEmpty(),
            name = if (entry.contentType == HistoryContentType.BATCH || name.isBlank()) summary(entry) else name,
            info = if (peer.isNullOrBlank()) size else "$size · $peer",
            time = if (date.toLocalDate() == today) formatHistoryTime(entry.createdAtEpochMs, zone) else datedTime.format(date),
            incoming = entry.direction == HistoryDirection.INCOMING,
            kind = kind,
        )
    }
}

private val archiveExtensions = setOf("zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst")

private fun String.singleLine(): String = substringBefore('\n').substringBefore('\r')
    .filterNot { it.isISOControl() || it in '\u202A'..'\u202E' || it in '\u2066'..'\u2069' }
    .trim()
