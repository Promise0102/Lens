package com.doraemon.windsend.ui.history

import androidx.compose.runtime.saveable.listSaver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.Body
import com.doraemon.windsend.ui.rust.HistoryCalendar
import com.doraemon.windsend.ui.rust.HistoryTree
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import com.doraemon.windsend.ui.rust.RustRing
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustDivider
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustScaffold
import com.doraemon.windsend.ui.home.HistoryPullBox
import com.doraemon.windsend.ui.rust.CanvasSegments
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.history.HistoryDirectionFilter
import com.doraemon.windsend.history.HistoryPeerOption
import com.doraemon.windsend.history.HistoryRetentionPolicy
import com.doraemon.windsend.history.HistoryTabFilter
import com.doraemon.windsend.history.HistoryUriAccess
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.history.TransferHistoryRepository
import com.doraemon.windsend.platform.ProvideAppClipboard
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.transfer.SavedDownloadItem
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.transfer.DownloadClipboardResult
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.layout.withoutBottom
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HistoryScreen(
    repository: TransferHistoryRepository,
    diagnostics: DiagnosticRecorder,
    isCurrentRoute: Boolean,
    incomingOpId: String?,
    onIncomingRequestConsumed: () -> Unit,
    settings: AppUiSettings,
    devices: List<DeviceProfile>,
    onRecordActionFailure: (deviceId: String, opId: String, err: Throwable) -> Unit,
    onRecordLoadFailure: (opId: String?, err: Throwable) -> Unit,
    onIncomingCopied: (String) -> Unit,
    onCopyDownload: suspend (String, SavedDownloadItem) -> DownloadClipboardResult?,
    onCopyText: (text: String, opId: String) -> Boolean,
    onCopyImage: suspend (uri: Uri, fileName: String, mimeType: String) -> Boolean,
    onSendTextToDevice: suspend (deviceId: String, text: String) -> Unit,
    onUploadFilesToDevice: (deviceId: String, uris: List<Uri>, uriAccess: HistoryUriAccess) -> Unit,
    onPostFeedback: (ActionFeedback) -> Unit,
    onOpenDiagnostics: (String) -> Unit,
    onBack: () -> Unit,
) = ProvideAppClipboard {
    val context = LocalContext.current
    val layoutDirection = LocalLayoutDirection.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val viewport = rememberSaveable(saver = historyPosition) { HistoryViewport() }
    val searchFocusRequester = remember { FocusRequester() }

    val devicesById = remember(devices) { devices.associateBy { it.id } }
    val changeVersion by repository.changeVersion.collectAsState()

    // Persist active filters across configuration changes and Diagnostics round-trips.
    var selectedTab by rememberSaveable { mutableStateOf(HistoryTabFilter.ALL) }
    var directionFilter by rememberSaveable { mutableStateOf(HistoryDirectionFilter.ALL) }
    var peerFilterId by rememberSaveable { mutableStateOf<String?>(null) }
    var searchActive by rememberSaveable { mutableStateOf(false) }
    var rawSearchQuery by rememberSaveable { mutableStateOf("") }
    var debouncedSearchQuery by rememberSaveable { mutableStateOf("") }
    var pinnedExpanded by rememberSaveable { mutableStateOf(true) }

    // Calendar identity also versions the list. Never key a composition by
    // a payload list whose structural comparison may visit every file.
    var results by remember { mutableStateOf(HistoryCalendar(emptyList())) }
    var distinctPeers by remember { mutableStateOf<List<HistoryPeerOption>>(emptyList()) }
    var hasMore by remember { mutableStateOf(false) }
    var isInitialLoading by remember { mutableStateOf(true) }
    var initialLoadCompleted by remember { mutableStateOf(false) }
    var loadFailed by remember { mutableStateOf(false) }
    var isRefreshing by remember { mutableStateOf(false) }
    var manualRefreshTick by remember { mutableIntStateOf(0) }
    var retryTick by remember { mutableIntStateOf(0) }

    val interactions = rememberSaveable(saver = HistoryInteractions.saver(diagnostics)) {
        HistoryInteractions(diagnostics)
    }

    val currentFilter = HistoryFilterState(
        tab = selectedTab,
        direction = directionFilter,
        peerDeviceId = peerFilterId,
        searchQuery = debouncedSearchQuery,
    )
    var lastFilter by remember { mutableStateOf(currentFilter) }
    var lastManualRefreshTick by remember { mutableIntStateOf(0) }

    fun postToastMessage(message: String, isError: Boolean = false) {
        onPostFeedback(ActionFeedback(id = 0L, message = message, isError = isError))
    }

    val actions = HistoryActionCoordinator(
        context = context,
        resources = resources,
        scope = scope,
        repository = repository,
        settings = settings,
        nextDiagnosticOpId = diagnostics::nextOperationId,
        onRecordActionFailure = onRecordActionFailure,
        clipboard = HistoryClipboard(diagnostics, onIncomingCopied),
        onCopyDownload = onCopyDownload,
        onCopyText = onCopyText,
        onCopyImage = onCopyImage,
        onSendTextToDevice = onSendTextToDevice,
        onUploadFilesToDevice = onUploadFilesToDevice,
        onPostFeedback = onPostFeedback,
        onOpenImagePreview = interactions::preview,
        onOpenEntryDetail = interactions::openFromList,
    )

    val request = remember(repository, currentFilter, changeVersion, manualRefreshTick, retryTick) { Any() }
    var ready by remember(request) { mutableStateOf(false) }
    var isLoadingMore by remember(request) { mutableStateOf(false) }
    val historyPage = RustUi.page(
        38, intArrayOf(
            isCurrentRoute.bit(), (incomingOpId != null).bit(), searchActive.bit(), rawSearchQuery.isBlank().bit(),
            ready.bit(), hasMore.bit(),
        ),
    )
    BackHandler(enabled = historyPage[1] != 0) {
        searchActive = false
        rawSearchQuery = ""
        debouncedSearchQuery = ""
    }

    LaunchedEffect(searchActive) {
        if (historyPage[1] != 0) {
            runCatching { searchFocusRequester.requestFocus() }
        }
    }

    LaunchedEffect(rawSearchQuery) {
        if (historyPage[2] == 0) {
            debouncedSearchQuery = ""
        } else {
            delay(historyPage[2].toLong())
            debouncedSearchQuery = rawSearchQuery.trim()
        }
    }

    // Keep cold start strictly zero-SQLite while still expiring stale unpinned entries
    // when read-only users revisit History without writing new transfers.
    LaunchedEffect(repository) {
        repository.scheduleOpenCleanupAsync()
    }

    LaunchedEffect(request) {
        val trigger = HistoryReloadPlanner.classifyTrigger(
            isInitialLoad = !initialLoadCompleted,
            previousFilter = lastFilter,
            currentFilter = currentFilter,
            previousManualRefreshTick = lastManualRefreshTick,
            currentManualRefreshTick = manualRefreshTick,
        )
        lastManualRefreshTick = manualRefreshTick
        val reload = HistoryReloadPlanner.plan(trigger, results.entries.size, viewport.first)
        if (reload[1] != 0) {
            isRefreshing = true
        }
        val detailAtStart = interactions.detail
        try {
            val peers = repository.getDistinctPeers()
            distinctPeers = peers
            val reconciledPeerId = HistoryReloadPlanner.reconcilePeerFilter(currentFilter.peerDeviceId, peers)
            val effectiveFilter = if (reconciledPeerId != currentFilter.peerDeviceId) {
                peerFilterId = reconciledPeerId
                currentFilter.copy(peerDeviceId = reconciledPeerId)
            } else {
                currentFilter
            }
            lastFilter = effectiveFilter

            val page = repository.queryPage(effectiveFilter.toQuery(offset = 0, limit = reload[0]))
            results = HistoryCalendar(page.items)
            hasMore = page.hasMore
            loadFailed = false
            initialLoadCompleted = true
            if (reload[2] != 0) {
                viewport.toStart()
            }
            ready = true
            interactions.refreshDetail(detailAtStart, page.items, repository::getEntryById)
        } catch (err: CancellationException) {
            throw err
        } catch (err: Throwable) {
            onRecordLoadFailure(null, err)
            if (results.entries.isEmpty()) {
                loadFailed = true
            } else {
                postToastMessage(resources.getString(R.string.history_load_failed_toast), isError = true)
            }
        } finally {
            isInitialLoading = false
            isRefreshing = false
        }
    }

    val calendar = results
    val snapshot = calendar.entries
    val tree = remember(calendar, isInitialLoading, loadFailed, pinnedExpanded, hasMore, isLoadingMore) {
        HistoryTree(calendar, isInitialLoading, loadFailed, pinnedExpanded, hasMore, isLoadingMore)
    }

    val contentCount = tree.count - if (isLoadingMore) 1 else 0
    // Loading inserts a footer, so neither footer visibility nor the loading
    // flag is an effect key. A failed fetch can be retried by scrolling back.
    LaunchedEffect(request, ready, hasMore, snapshot.size, contentCount) {
        if (historyPage[3] == 0) return@LaunchedEffect
        snapshotFlow {
            val last = viewport.last
            RustUi.page(21, intArrayOf(contentCount, last))[0] != 0
        }.collect { nearEnd ->
            if (!nearEnd) return@collect
            isLoadingMore = true
            try {
                val nextPage = repository.queryPage(currentFilter.toQuery(offset = results.entries.size))
                val existingIds = results.entries.mapTo(HashSet(results.entries.size)) { it.id }
                val appended = nextPage.items.filterNot { it.id in existingIds }
                results = HistoryCalendar(results.entries + appended)
                hasMore = nextPage.hasMore
            } catch (err: CancellationException) {
                throw err
            } catch (err: Throwable) {
                onRecordLoadFailure(null, err)
                postToastMessage(resources.getString(R.string.history_load_failed_toast), isError = true)
            } finally {
                isLoadingMore = false
            }
        }
    }

    RustScaffold(
        topBar = {
            HistoryTopBar(
                interactions = interactions,
                searchActive = searchActive,
                rawSearchQuery = rawSearchQuery,
                searchFocusRequester = searchFocusRequester,
                onSearchQueryChange = { next ->
                    rawSearchQuery = next
                    if (next.isEmpty()) debouncedSearchQuery = ""
                },
                onEnterSearch = { searchActive = true },
                onExitSearch = {
                    searchActive = false
                    rawSearchQuery = ""
                    debouncedSearchQuery = ""
                },
                onBack = onBack,
                onRequestCleanup = { interactions.show(HistoryInteraction.Cleanup()) },
                onRequestClear = { interactions.show(HistoryInteraction.Clear()) },
            )
        },
    ) { innerPadding ->
        RustColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding.withoutBottom(layoutDirection)),
        ) {
            CanvasSegments(listOf(
                HistoryTabFilter.ALL to stringResource(R.string.history_tab_all),
                HistoryTabFilter.TEXT to stringResource(R.string.history_tab_text),
                HistoryTabFilter.FILES to stringResource(R.string.history_tab_files),
            ), selectedTab) { selectedTab = it }

            HistoryFilterBar(
                interactions = interactions,
                directionFilter = directionFilter,
                peerFilterId = peerFilterId,
                distinctPeers = distinctPeers,
                devicesById = devicesById,
                onDirectionFilterChange = { directionFilter = it },
                onPeerFilterChange = { peerFilterId = it },
                onResetBarFilters = {
                    directionFilter = HistoryDirectionFilter.ALL
                    peerFilterId = null
                },
            )

            RustDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f))

            when (tree.body) {
                Body.Loading -> RustBox(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    RustRing()
                }

                Body.Empty, Body.Failed -> HistoryStatus(
                    failed = tree.body == Body.Failed,
                    onRetry = {
                        loadFailed = false
                        isInitialLoading = true
                        initialLoadCompleted = false
                        retryTick++
                    },
                    filtered = currentFilter.hasActiveFilter,
                    onResetFilters = {
                        selectedTab = HistoryTabFilter.ALL
                        directionFilter = HistoryDirectionFilter.ALL
                        peerFilterId = null
                        rawSearchQuery = ""
                        debouncedSearchQuery = ""
                        searchActive = false
                    },
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(bottom = innerPadding.calculateBottomPadding()),
                )

                Body.Content -> HistoryPullBox(
                    isRefreshing = isRefreshing,
                    onRefresh = { manualRefreshTick++ },
                    modifier = Modifier.weight(1f),
                ) { listModifier, pull ->
                    val scheme = MaterialTheme.colorScheme
                    val bottom = with(LocalDensity.current) { innerPadding.calculateBottomPadding().roundToPx() }
                    val reset = viewport.reset
                    key(resources, scheme.surface, scheme.primary, scheme.onSurface) {
                        AndroidView(
                            modifier = listModifier,
                            factory = { HistoryList(NativeFeed(it, resources, scheme), interactions, scope, viewport) },
                            update = { list ->
                                list.bind(calendar, tree, devicesById, settings, isCurrentRoute, pinnedExpanded,
                                    bottom, reset, pull, HistoryListActions(
                                        toggle = { pinnedExpanded = !pinnedExpanded },
                                        primary = { actions.performPrimaryAction(it, ::postToastMessage) },
                                        folder = { actions.openSavedFolder(it, ::postToastMessage) },
                                        file = { entry, file -> actions.openFileItem(entry, file, ::postToastMessage) },
                                        share = { actions.shareEntry(it, ::postToastMessage) },
                                        pin = { item ->
                                            scope.launch { repository.setPinned(item.id, !item.isPinned) }
                                        },
                                    ))
                            },
                        )
                    }
                }
            }
        }
    }

    // RustTransition retains outgoing screens. Transfer the intent to the page before any
    // suspension, so a late SQLite result never needs to write to navigation state.
    if (historyPage[0] == 0) {
        SideEffect { interactions.show(HistoryInteraction.Browsing) }
        return@ProvideAppClipboard
    }
    if (historyPage[0] == 1) {
        SideEffect {
            interactions.show(HistoryInteraction.Lookup.Incoming(checkNotNull(incomingOpId)))
            onIncomingRequestConsumed()
        }
        return@ProvideAppClipboard
    }

    // The same sheet owns the loaded body, scroll position and selection beneath any child window.
    val detail = interactions.detail
    val detailFeedback = remember(detail) { HistoryModalFeedback() }
    if (detail != null) {
        key(detail) {
            val entry = detail.entry

            fun withActiveDetail(action: (TransferHistoryEntry) -> Unit) {
                if (interactions.current === detail) action(detail.entry)
            }

            val detailScope = rememberCoroutineScope()
            HistoryDetailSheet(
                entry = entry,
                onCopyDownload = { target ->
                    withActiveDetail {
                        detailScope.launch {
                            actions.copyDownload(target) { message, error ->
                                if (interactions.current === detail) detailFeedback.post(message, error)
                            }
                        }
                    }
                },
                peerDisplayName = entry.resolvePeerDisplayName(devicesById),
                inlineFeedback = detailFeedback.current,
                onDismissInlineFeedback = detailFeedback::dismiss,
                onLoadTextContent = repository::loadTextContent,
                onCopyDisplayedText = { content ->
                    if (interactions.current !== detail) return@HistoryDetailSheet
                    actions.copyText(entry, content) { message, isError ->
                        if (isError) {
                            detailFeedback.post(message, true)
                        } else if (interactions.dismiss(detail)) {
                            postToastMessage(message)
                        }
                    }
                },
                onPrimaryAction = { withActiveDetail { actions.performPrimaryAction(it, detailFeedback::post) } },
                onOpenFileItem = { item -> withActiveDetail { actions.openFileItem(it, item, detailFeedback::post) } },
                onShare = { withActiveDetail { actions.shareEntry(it, detailFeedback::post) } },
                onResend = { interactions.show(HistoryInteraction.Resend(detail)) },
                onTogglePin = {
                    withActiveDetail { target -> scope.launch { repository.setPinned(target.id, !target.isPinned) } }
                },
                onDelete = { interactions.show(HistoryInteraction.Delete(detail)) },
                onOpenDiagnostics = { opId ->
                    if (interactions.dismiss(detail)) onOpenDiagnostics(opId)
                },
                onDismiss = { interactions.dismiss(detail) },
            )
        }
    }

    when (val modal = interactions.current) {
        HistoryInteraction.Browsing, is HistoryInteraction.Detail, is HistoryInteraction.Menu -> Unit
        is HistoryInteraction.Lookup -> LaunchedEffect(modal) {
            interactions.resolve(
                request = modal,
                incoming = repository::incomingResult,
                byId = repository::getEntryById,
                onMissing = { postToastMessage(resources.getString(R.string.history_result_missing), true) },
                onFailure = { error ->
                    onRecordLoadFailure((modal as? HistoryInteraction.Lookup.Incoming)?.opId, error)
                    postToastMessage(resources.getString(R.string.history_load_failed_toast), true)
                },
            )
        }

        is HistoryInteraction.Preview -> key(modal) {
            val feedback = remember { HistoryModalFeedback() }
            HistoryImagePreviewDialog(
                file = modal.file,
                inlineFeedback = feedback.current,
                onDismissInlineFeedback = feedback::dismiss,
                onCopyImage = { actions.copyPreviewImage(modal, feedback::post) },
                onShare = { actions.sharePreviewImage(modal.file, feedback::post) },
                onOpenExternally = { actions.openExternalFile(modal.file, feedback::post) },
                onDismiss = { interactions.dismiss(modal) },
            )
        }

        is HistoryInteraction.Delete -> key(modal) {
            HistoryDeleteConfirmDialog(
                onConfirm = { interactions.confirm(modal, actions::deleteEntry) },
                onDismiss = { interactions.dismiss(modal) },
            )
        }

        // Devices can also disappear while the picker is already open.
        is HistoryInteraction.Resend -> key(modal) {
            val payload = modal.entry.filesPayload
            val plan = RustUi.page(
                40, intArrayOf(
                    devices.size, (modal.parent != null).bit(), modal.entry.contentType.dbValue,
                    (payload.firstItem != null).bit(),
                ),
            )
            if (plan[0] <= 0) {
                SideEffect {
                    if (interactions.dismiss(modal)) {
                        val message = resources.getString(R.string.history_resend_no_devices)
                        if (plan[0] == -1) detailFeedback.post(message, true) else postToastMessage(message, true)
                    }
                }
            } else {
                val summary = when (plan[1]) {
                    1 -> modal.entry.textPreview.orEmpty().take(plan[2])
                    2 -> checkNotNull(payload.firstItem).name
                    3 -> formatBatchSummary(resources, payload)
                    else -> resources.getString(R.string.history_type_file)
                }
                HistoryResendDeviceDialog(
                    devices = devices,
                    contentSummary = summary,
                    onSelectDevice = { chosen ->
                        interactions.confirm(modal) { entry -> actions.resendToDevice(entry, chosen, ::postToastMessage) }
                    },
                    onDismiss = { interactions.dismiss(modal) },
                )
            }
        }

        is HistoryInteraction.Cleanup -> {
            HistoryCleanupConfirmDialog(
                maxDays = settings.historyMaxDays,
                maxCount = settings.historyMaxCount,
                onConfirm = {
                    if (!interactions.dismiss(modal)) return@HistoryCleanupConfirmDialog
                    scope.launch {
                        val summary = repository.runCleanup(
                            policy = HistoryRetentionPolicy(
                                maxDays = settings.historyMaxDays,
                                maxCount = settings.historyMaxCount,
                            ),
                            sweepOrphans = true,
                        )
                        val msg = if (summary.totalDeletedRecords > 0) {
                            resources.getQuantityString(
                                R.plurals.history_cleanup_result,
                                summary.totalDeletedRecords,
                                summary.totalDeletedRecords,
                            )
                        } else {
                            resources.getString(R.string.history_cleanup_nothing)
                        }
                        postToastMessage(msg)
                    }
                },
                onDismiss = { interactions.dismiss(modal) },
            )
        }

        is HistoryInteraction.Clear -> {
            HistoryClearConfirmDialog(
                onConfirm = { includePinned ->
                    if (interactions.dismiss(modal)) actions.clearHistory(includePinned)
                },
                onDismiss = { interactions.dismiss(modal) },
            )
        }
    }
}

// Async file actions may finish after the modal closes. Their feedback stays with that window.
private class HistoryModalFeedback {
    private var sequence = 0L
    var current by mutableStateOf<InlineModalFeedback?>(null)
        private set

    fun post(message: String, isError: Boolean) {
        current = InlineModalFeedback(++sequence, message, isError)
    }

    fun dismiss() {
        current = null
    }
}

internal class HistoryViewport(var first: Int = 0, var inset: Int = 0) {
    var last by mutableIntStateOf(-1)
    var reset by mutableIntStateOf(0)
        private set
    fun toStart() {
        first = 0
        inset = 0
        last = -1
        reset++
    }
}

private val historyPosition = listSaver<HistoryViewport, Int>(
    save = { listOf(it.first, it.inset) },
    restore = { HistoryViewport(it[0], it[1]) },
)
