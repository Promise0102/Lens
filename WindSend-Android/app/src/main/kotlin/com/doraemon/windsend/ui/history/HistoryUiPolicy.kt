package com.doraemon.windsend.ui.history

import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryDirectionFilter
import com.doraemon.windsend.history.HistoryPeerOption
import com.doraemon.windsend.history.HistoryQuery
import com.doraemon.windsend.history.HistoryTabFilter
import com.doraemon.windsend.history.HistoryTextContent
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.protocol.transfer.SavedDownloadItem

/**
 * Semantic primary action presented in [HistoryDetailSheet] for a history entry.
 *
 * Outgoing batches have no local download folder. Promoting resend avoids sending
 * users to an unrelated directory or offering the same action twice.
 */
internal sealed interface HistoryDetailPrimaryAction {
    data class CopyText(val content: HistoryTextContent.Readable) : HistoryDetailPrimaryAction
    data object PreviewImage : HistoryDetailPrimaryAction
    data object OpenFile : HistoryDetailPrimaryAction
    data object OpenSavedFolder : HistoryDetailPrimaryAction
    data object ResendToDevice : HistoryDetailPrimaryAction
}

internal data class HistoryDownloadCopy(val item: SavedDownloadItem, val incomingOpId: String?)

internal enum class DetailButton { Primary, Share, Copy, Resend, Delete }

internal data class HistoryDetailActionPlan(
    val primaryAction: HistoryDetailPrimaryAction?,
    val buttons: List<DetailButton>,
    val downloadCopy: HistoryDownloadCopy? = null,
) {
    val showSeparateResendButton get() = DetailButton.Resend in buttons
    val supportsShare get() = DetailButton.Share in buttons
}

/**
 * Single source of truth for direction-aware action eligibility across list cards, overflow menus,
 * and the detail sheet.
 */
internal object HistoryActionPolicy {
    fun detailActionPlan(
        entry: TransferHistoryEntry,
        textContent: HistoryTextContent? = entry.cachedFullText,
    ): HistoryDetailActionPlan {
        val download = entry.standaloneDownload
        val flags = flags(entry) or
            (if (textContent is HistoryTextContent.Readable) 4 else 0) or
            (if (textContent is HistoryTextContent.Complete) 8 else 0) or
            (if (download != null) 16 else 0)
        val plan = RustUi.page(7, intArrayOf(entry.contentType.dbValue, flags))
        val buttons = plan.drop(1).map { DetailButton.entries[it] }
        return HistoryDetailActionPlan(
            primaryAction = when (plan[0]) {
                1 -> (textContent as? HistoryTextContent.Readable)?.let { HistoryDetailPrimaryAction.CopyText(it) }
                2 -> HistoryDetailPrimaryAction.OpenFile
                3 -> HistoryDetailPrimaryAction.PreviewImage
                4 -> HistoryDetailPrimaryAction.OpenSavedFolder
                5 -> HistoryDetailPrimaryAction.ResendToDevice
                else -> null
            },
            buttons = buttons,
            downloadCopy = if (DetailButton.Copy in buttons && download != null) {
                HistoryDownloadCopy(download, entry.diagnosticOpId)
            } else null,
        )
    }

    internal fun flags(entry: TransferHistoryEntry): Int =
        (if (entry.direction == HistoryDirection.INCOMING) 1 else 0) or
            (if (entry.filesPayload.totalFileCount > 0) 2 else 0)

    fun supportsSystemShare(entry: TransferHistoryEntry) =
        RustUi.history(entry.contentType.dbValue, flags(entry)) and 64 != 0

    fun supportsOpenSavedFolder(entry: TransferHistoryEntry) =
        RustUi.history(entry.contentType.dbValue, flags(entry)) and 7 == 4
}

/**
 * Explicit reason why [HistoryScreen] reloads page 0 so UI chrome (such as pull-to-refresh
 * spinner visibility and pagination depth preservation) never relies on fragile boolean heuristics.
 */
internal enum class HistoryLoadTrigger {
    INITIAL,
    FILTER_CHANGE,
    MANUAL_REFRESH,
    REPOSITORY_CHANGE,
}

internal data class HistoryFilterState(
    val tab: HistoryTabFilter = HistoryTabFilter.ALL,
    val direction: HistoryDirectionFilter = HistoryDirectionFilter.ALL,
    val peerDeviceId: String? = null,
    val searchQuery: String = "",
) {
    val hasActiveFilter: Boolean
        get() = tab != HistoryTabFilter.ALL ||
            direction != HistoryDirectionFilter.ALL ||
            peerDeviceId != null ||
            searchQuery.isNotEmpty()

    fun toQuery(offset: Int, limit: Int = HistoryQuery.DEFAULT_PAGE_SIZE): HistoryQuery {
        return HistoryQuery(
            tab = tab,
            direction = direction,
            peerDeviceId = peerDeviceId,
            searchQuery = searchQuery,
            limit = limit,
            offset = offset,
        )
    }
}

internal object HistoryReloadPlanner {
    fun classifyTrigger(
        isInitialLoad: Boolean,
        previousFilter: HistoryFilterState,
        currentFilter: HistoryFilterState,
        previousManualRefreshTick: Int,
        currentManualRefreshTick: Int,
    ): HistoryLoadTrigger {
        val nodes = RustUi.page(21, intArrayOf(
            isInitialLoad.bit(), (currentManualRefreshTick != previousManualRefreshTick).bit(),
            (currentFilter != previousFilter).bit(),
        ))
        return HistoryLoadTrigger.entries[nodes[0]]
    }

    fun plan(trigger: HistoryLoadTrigger, loaded: Int, firstVisible: Int) =
        RustUi.page(21, intArrayOf(trigger.ordinal, loaded, HistoryQuery.DEFAULT_PAGE_SIZE, firstVisible))

    fun shouldShowPullSpinner(trigger: HistoryLoadTrigger) = plan(trigger, 0, 0)[1] != 0

    fun computeFetchLimit(trigger: HistoryLoadTrigger, loadedEntryCount: Int) = plan(trigger, loadedEntryCount, 0)[0]

    /**
     * Drops a stale device filter once every record for that peer has been deleted or cleared so
     * the user never gets trapped in a ghost filtered-empty canvas whose chip is hidden.
     */
    fun reconcilePeerFilter(
        currentPeerFilterId: String?,
        availablePeers: List<HistoryPeerOption>,
    ): String? {
        if (currentPeerFilterId == null) return null
        return currentPeerFilterId.takeIf { selectedId ->
            availablePeers.any { it.deviceId == selectedId }
        }
    }
}

/**
 * Feedback message rendered inside modal windows (`ModalBottomSheet` / fullscreen `Dialog`) that
 * sit in separate Android windows above [com.doraemon.windsend.ui.home.ActionFeedbackBar].
 */
internal data class InlineModalFeedback(
    val id: Long,
    val message: String,
    val isError: Boolean = false,
)
