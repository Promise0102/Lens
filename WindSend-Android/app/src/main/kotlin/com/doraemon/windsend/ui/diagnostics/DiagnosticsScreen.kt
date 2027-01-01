package com.doraemon.windsend.ui.diagnostics

import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import androidx.compose.runtime.key
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustLabelAction
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import com.doraemon.windsend.ui.rust.RustDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticEvent
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.DiagnosticStats
import com.doraemon.windsend.diagnostics.PersistedEventHistory
import com.doraemon.windsend.platform.UserErrorMessageMapper
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.StartupMetrics
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private enum class LogCommand(val label: Int, val icon: String) {
    Check(R.string.diagnostics_self_check, "play"),
    Clear(R.string.diagnostics_clear_logs, "delete"),
    Copy(R.string.diagnostics_menu_copy_visible, "content_copy"),
    Visible(R.string.diagnostics_menu_export_visible, "share"),
    Filtered(R.string.diagnostics_menu_export_filtered, "share"),
    Full(R.string.diagnostics_menu_export_full, "description"),
}

@Composable
fun DiagnosticsScreen(
    recorder: DiagnosticRecorder,
    startupMetrics: StartupMetrics,
    devices: List<DeviceProfile> = emptyList(),
    pendingQuery: String?,
    onQueryConsumed: () -> Unit,
    onBack: () -> Unit,
    onCopyEvent: (String) -> Boolean,
    onExportBundle: suspend () -> Result<Unit>,
    onExportFilteredBundle: suspend (
        events: List<DiagnosticEvent>,
        filterSummary: String,
        deviceNamesById: Map<String, String>,
    ) -> Result<Unit>,
) {
    val layoutDirection = LocalLayoutDirection.current
    val resources = LocalResources.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val snackbarHostState = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()

    val deviceNamesById = remember(devices) {
        devices.associate { it.id to it.name }
    }

    var refreshTick by remember { mutableIntStateOf(0) }
    var liveTailEnabled by rememberSaveable { mutableStateOf(true) }
    var sourceMode by rememberSaveable { mutableStateOf(DiagnosticLogSource.CURRENT_SESSION) }
    var searchQuery by rememberSaveable { mutableStateOf(pendingQuery.orEmpty()) }
    var minLevelFilter by rememberSaveable { mutableStateOf(DiagnosticLevel.TRACE) }
    var stageFilter by rememberSaveable { mutableStateOf<DiagnosticStage?>(null) }
    var showClearDialog by remember { mutableStateOf(false) }
    var showExportMenu by remember { mutableStateOf(false) }

    // Returning from history restores the user's filters. Only a new request may reset them.
    LaunchedEffect(pendingQuery) {
        val query = pendingQuery ?: return@LaunchedEffect
        showClearDialog = false
        showExportMenu = false
        searchQuery = query
        minLevelFilter = DiagnosticLevel.TRACE
        stageFilter = null
        sourceMode = resolveInitialDiagnosticSource(
            initialQuery = query,
            currentSessionEvents = recorder.recentEvents(),
            deviceNameResolver = deviceNamesById::get,
        )
        refreshTick++
        onQueryConsumed()
    }

    // Event-driven Live Tail: zero wakeups when idle, <=4 refreshes/sec under transfer bursts,
    // and automatically detached while backgrounded or viewing Disk History.
    LaunchedEffect(recorder, lifecycleOwner, liveTailEnabled, sourceMode) {
        if (!liveTailEnabled || sourceMode != DiagnosticLogSource.CURRENT_SESSION) return@LaunchedEffect
        lifecycleOwner.lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val signals = Channel<Unit>(Channel.CONFLATED)
            val registration = recorder.addChangeListener { signals.trySend(Unit) }
            try {
                refreshTick++
                for (signal in signals) {
                    refreshTick++
                    delay(LIVE_TAIL_COALESCE_MS)
                }
            } finally {
                registration.close()
                signals.close()
            }
        }
    }

    var stats by remember {
        mutableStateOf(
            DiagnosticStats(
                totalRecorded = recorder.recordedCount(),
                droppedCount = 0L,
                inMemoryCount = 0,
                diskFileCount = 0,
                diskTotalBytes = 0L,
            ),
        )
    }
    var persistedHistory by remember { mutableStateOf<PersistedEventHistory?>(null) }
    var isLoadingDisk by remember { mutableStateOf(false) }

    // Keep disk stat() and JSONL parsing strictly off the UI thread so search & scrolling stay 60-120fps.
    LaunchedEffect(refreshTick, sourceMode) {
        if (sourceMode == DiagnosticLogSource.DISK_HISTORY) {
            isLoadingDisk = true
        }
        val (loadedStats, loadedHistory) = withContext(Dispatchers.IO) {
            val nextStats = recorder.stats()
            val nextHistory = if (sourceMode == DiagnosticLogSource.DISK_HISTORY) {
                recorder.readPersistedHistory()
            } else {
                null
            }
            nextStats to nextHistory
        }
        stats = loadedStats
        if (loadedHistory != null) {
            persistedHistory = loadedHistory
        }
        isLoadingDisk = false
    }

    val rawEvents = remember(refreshTick, sourceMode, persistedHistory) {
        when (sourceMode) {
            DiagnosticLogSource.CURRENT_SESSION -> recorder.recentEvents()
            DiagnosticLogSource.DISK_HISTORY -> persistedHistory?.events.orEmpty()
        }
    }
    val filteredChronological = remember(rawEvents, searchQuery, minLevelFilter, stageFilter, deviceNamesById) {
        DiagnosticRecorder.filterEvents(
            events = rawEvents,
            minLevel = minLevelFilter,
            stage = stageFilter,
            query = searchQuery,
            deviceNameResolver = deviceNamesById::get,
        )
    }
    val eventRows = remember(filteredChronological) {
        buildStableEventRowsReversed(filteredChronological)
    }
    val filtersActive = hasActiveDiagnosticFilters(searchQuery, minLevelFilter, stageFilter)

    val width = LocalWindowInfo.current.containerDpSize.width.value.toInt()
    val density = LocalDensity.current
    val scale = (density.fontScale * 1000).toInt()
    val disk = sourceMode == DiagnosticLogSource.DISK_HISTORY
    val layout = remember(filteredChronological.size, filtersActive, isLoadingDisk, disk, width, scale,
        searchQuery.isNotEmpty(), minLevelFilter, stageFilter) {
        LogPlan(intArrayOf(filteredChronological.size, filtersActive.bit(), isLoadingDisk.bit(),
            disk.bit(), width, scale, searchQuery.isNotEmpty().bit(), DiagnosticLevel.entries.size,
            DiagnosticStage.entries.size, minLevelFilter.ordinal, stageFilter?.ordinal ?: -1))
    }
    val page = layout.menu
    val compact = page[3] != 0
    val cursor = rememberSaveable { intArrayOf(-1, -1, -1, 0) }
    val crashes = remember(persistedHistory, disk) {
        if (disk) persistedHistory?.let { countRecordedCrashes(it.events) } ?: 0 else 0
    }

    fun showImmediateSnackbar(message: String) {
        scope.launch {
            snackbarHostState.currentSnackbarData?.dismiss()
            snackbarHostState.showSnackbar(message)
        }
    }

    fun copyVisibleEvents() {
        val result = formatEventsForClipboard(
            chronologicalEvents = filteredChronological,
            deviceNamesById = deviceNamesById,
        )
        val message = when (result) {
            FormattedTraceClipboardResult.Empty -> null
            FormattedTraceClipboardResult.TooLarge -> resources.getString(R.string.diagnostics_copy_too_large)
            is FormattedTraceClipboardResult.Ready -> {
                if (onCopyEvent(result.text)) {
                    resources.getQuantityString(
                        R.plurals.diagnostics_filtered_copied,
                        result.eventCount,
                        result.eventCount,
                    )
                } else {
                    resources.getString(R.string.history_copy_text_failed)
                }
            }
        }
        if (message != null) {
            showImmediateSnackbar(message)
        }
    }

    fun exportFilteredEvents() {
        if (filteredChronological.isEmpty()) return
        val snapshot = filteredChronological.toList()
        val summary = buildFilterSummary(
            sourceMode = sourceMode,
            searchQuery = searchQuery,
            minLevel = minLevelFilter,
            stageFilter = stageFilter,
        )
        scope.launch {
            val result = onExportFilteredBundle(snapshot, summary, deviceNamesById)
            result.onFailure { err ->
                showImmediateSnackbar(
                    resources.getString(
                        R.string.diagnostics_export_failed,
                        UserErrorMessageMapper.formatThrowable(resources, err),
                    ),
                )
            }
        }
    }

    fun resetFilters() {
        searchQuery = ""
        minLevelFilter = DiagnosticLevel.TRACE
        stageFilter = null
    }

    fun runCommand(command: LogCommand) {
        showExportMenu = false
        when (command) {
            LogCommand.Check -> {
                emitSelfCheckTrace(recorder)
                refreshTick++
                showImmediateSnackbar(resources.getString(R.string.diagnostics_self_check_recorded))
            }
            LogCommand.Clear -> showClearDialog = true
            LogCommand.Copy -> copyVisibleEvents()
            LogCommand.Visible, LogCommand.Filtered -> exportFilteredEvents()
            LogCommand.Full -> scope.launch {
                onExportBundle().onFailure { err ->
                    showImmediateSnackbar(resources.getString(
                        R.string.diagnostics_export_failed, UserErrorMessageMapper.formatThrowable(resources, err),
                    ))
                }
            }
        }
    }

    val toolbar = buildList {
        add(UiAction("back", resources.getString(R.string.common_back), tap = onBack))
        if (!compact) add(UiAction("play", resources.getString(R.string.diagnostics_self_check)) { runCommand(LogCommand.Check) })
        add(UiAction("refresh", resources.getString(R.string.diagnostics_refresh)) { refreshTick++ })
        if (!compact) add(UiAction("delete", resources.getString(R.string.diagnostics_clear_logs)) { runCommand(LogCommand.Clear) })
        add(UiAction(if (compact) "more" else "share", resources.getString(
            if (compact) R.string.home_more_options else R.string.diagnostics_export)) { showExportMenu = true })
    }
    val commands = if (!showExportMenu) emptyList() else page.drop(5).map { id ->
        val command = LogCommand.entries[id]
        val scoped = command == LogCommand.Copy || command == LogCommand.Visible || command == LogCommand.Filtered
        val text = if (scoped) resources.getString(command.label, filteredChronological.size)
            else resources.getString(command.label)
        UiAction(command.icon, text, !scoped || page[4] != 0) { runCommand(command) }
    }
    val colors = MaterialTheme.colorScheme
    RustBox(
        Modifier.fillMaxSize().rustChrome(Chrome.Page, fill = colors.background)
            .windowInsetsPadding(WindowInsets.safeDrawing),
        contentAlignment = Alignment.TopCenter,
    ) {
        key(colors, density, resources.configuration.locales, layoutDirection) {
            AndroidView(
                modifier = Modifier.centeredMaxContentWidth().fillMaxSize(),
                factory = { context ->
                    val feed = NativeFeed(context, resources, colors)
                    DiagnosticWindow(feed, PanelStyle(colors.surface.luminance() < .5f, feed.accent,
                        density.fontScale, feed.rtl), cursor)
                },
                update = { window ->
                    window.chrome(toolbar, commands, showExportMenu) { showExportMenu = false }
                    window.bind(layout, stats, startupMetrics, persistedHistory, crashes, liveTailEnabled,
                        isLoadingDisk, eventRows, rawEvents.size, searchQuery, deviceNamesById,
                        onQuery = { searchQuery = it },
                        onLive = { liveTailEnabled = !liveTailEnabled },
                        onSource = { sourceMode = it },
                        onLevel = { minLevelFilter = it },
                        onStage = { stageFilter = it },
                        onFilter = { query ->
                            searchQuery = query
                            minLevelFilter = DiagnosticLevel.TRACE
                            stageFilter = null
                        },
                        onCopy = { event ->
                            val formatted = DiagnosticRecorder.formatEventForClipboard(event, deviceNamesById::get)
                            showImmediateSnackbar(resources.getString(if (onCopyEvent(formatted))
                                R.string.diagnostics_event_copied else R.string.history_copy_text_failed))
                        },
                        onCopyMatches = ::copyVisibleEvents,
                        onExport = ::exportFilteredEvents,
                        onReset = ::resetFilters,
                    )
                },
            )
        }
        SnackbarHost(snackbarHostState, modifier = Modifier.align(Alignment.BottomCenter))
    }

    if (showClearDialog) {
        RustDialog(
            onDismissRequest = { showClearDialog = false },
            title = { RustText(stringResource(R.string.diagnostics_clear_title)) },
            text = { RustText(stringResource(R.string.diagnostics_clear_message)) },
            dismissButton = {
                RustLabelAction(stringResource(R.string.common_cancel), onClick = { showClearDialog = false })
            },
            confirmButton = {
                RustLabelAction(
                    label = stringResource(R.string.common_clear),
                    onClick = {
                        showClearDialog = false
                        scope.launch {
                            withContext(Dispatchers.IO) { recorder.clear() }
                            persistedHistory = null
                            refreshTick++
                        }
                    },
                )
            },
        )
    }
}

private fun emitSelfCheckTrace(recorder: DiagnosticRecorder) {
    val trace = recorder.startOperation(
        stage = DiagnosticStage.PROTOCOL,
        event = "self_check.start",
        fields = mapOf(
            "secretKeyHex" to "00112233445566778899aabbccddeeff",
            "mode" to "diagnostics_probe",
        ),
    )
    trace.complete(
        event = "self_check.complete",
        fields = mapOf("result" to "ok"),
    )
}

private const val LIVE_TAIL_COALESCE_MS: Long = 250L
