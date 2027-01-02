package com.doraemon.windsend

import com.doraemon.windsend.ui.rust.RustTransition
import android.content.Context
import android.content.Intent
import android.os.Build
import com.doraemon.windsend.ui.rust.rustMotion
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.runtime.saveable.rememberSaveable
import com.doraemon.windsend.ui.home.tabIndex
import androidx.compose.ui.platform.LocalConfiguration
import com.doraemon.windsend.ui.home.LensBlue
import com.doraemon.windsend.ui.home.LensColors
import com.doraemon.windsend.ui.home.LensCommand
import com.doraemon.windsend.ui.home.LensNavigation
import com.doraemon.windsend.ui.home.lensField
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.background
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.diagnostics.DiagnosticEvent
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.putFailureDetails
import com.doraemon.windsend.platform.FilePickerLaunchCoordinator
import com.doraemon.windsend.platform.PickerDiagnosticEvent
import com.doraemon.windsend.platform.classifyErrorKind
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.shortcut.LauncherShortcuts
import com.doraemon.windsend.ui.backup.BackupScreen
import com.doraemon.windsend.ui.device.CertificateDetailScreen
import com.doraemon.windsend.ui.device.DeviceSettingsScreen
import com.doraemon.windsend.ui.device.DeviceSortScreen
import com.doraemon.windsend.ui.device.TextComposerScreen
import com.doraemon.windsend.ui.device.ComposerDrafts
import com.doraemon.windsend.ui.diagnostics.DiagnosticsScreen
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.feedback.FeedbackLaunchers
import com.doraemon.windsend.ui.history.HistoryScreen
import com.doraemon.windsend.ui.home.ActionFeedbackBar
import com.doraemon.windsend.ui.home.FeedbackActions
import com.doraemon.windsend.ui.home.FeedbackReview
import com.doraemon.windsend.ui.home.FeedbackReviewAction
import com.doraemon.windsend.ui.home.feedbackReviewPrompt
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.home.HomeFilePickers
import com.doraemon.windsend.ui.home.FeedbackTimeout
import com.doraemon.windsend.ui.home.HomeFeedbackMapper
import com.doraemon.windsend.ui.home.HomeScreen
import com.doraemon.windsend.ui.settings.SettingsScreen
import com.doraemon.windsend.ui.sync.ClipboardSyncScreen
import com.doraemon.windsend.ui.theme.ThemePreference

/**
 * Root Compose navigation shell and shared [ActionFeedbackBar] host for [MainActivity], separated
 * from Android Activity lifecycle & splash-gate plumbing so both remain compact and readable.
 */
@Composable
internal fun MainAppContent(
    sessions: MainWindowState,
    filePickers: HomeFilePickers,
    activityContext: Context,
    graph: AppGraph,
    frame: WindowFrame,
    composerDrafts: ComposerDrafts,
    onRouteChange: (AppRoute) -> Unit,
    effectiveDark: Boolean,
    onRequestNotificationPermission: () -> Unit,
    onOpenNotificationSettings: () -> Unit,
    onExportDiagnostics: suspend () -> Result<Unit>,
    onExportFilteredDiagnostics: suspend (
        events: List<DiagnosticEvent>,
        filterSummary: String,
        deviceNamesById: Map<String, String>,
    ) -> Result<Unit>,
) {
    val route = frame.route
    val settings = frame.settings
    val startupMetrics = frame.startup
    val deviceStoreState = frame.store
    val devices = (deviceStoreState as? DeviceStoreState.Ready)?.devices.orEmpty()
    val activeTransfers = frame.transfers
    val routePlan = frame.plan
    val backupSession = frame.backup
    val localizedResources = LocalResources.current
    val settingsStore = graph.settingsStore
    val localizedContext = LocalContext.current
    val surface = MaterialTheme.colorScheme
    val shortcuts = remember(localizedContext, graph) { LauncherShortcuts(localizedContext, graph.diagnostics) }
    if (routePlan[10] != 0) {
        // Active tiles can outlive the process and retain a label from the previous locale.
        LaunchedEffect(graph, localizedResources.configuration.locales) {
            graph.clipboardTiles.refreshAll()
        }
    }
    if (routePlan[10] == 2) {
        val shortcutNames = remember(devices) { devices.associate { it.id to it.name } }
        LaunchedEffect(shortcutNames, shortcuts) { shortcuts.refreshLabels(shortcutNames) }
    }
    val results = sessions.results
    val actions = sessions.actions
    val entry = results.feedback
    // A history deletion can withdraw a single action without replacing the entry.
    val activeFeedback by remember(entry, localizedResources) {
        derivedStateOf { entry?.let { HomeFeedbackMapper.resolve(localizedResources, it) } }
    }

    val openDiagnostics: ((String) -> Unit)? = if (routePlan[2] == 0) null else { opId ->
        onRouteChange(route.openDiagnostics(opId))
    }
    var reviewing by retain(route) { mutableStateOf<FeedbackReview?>(null) }
    reviewing?.let { selection ->
        ShowPrompt(localizedResources.feedbackReviewPrompt(
            review = selection,
            availableCopies = results.interruptedCopies,
            onOpenDiagnostics = openDiagnostics,
            onCopy = results::copyInterrupted,
            onClearCopies = {
                results.clearInterruptedCopies(selection.copies)
                reviewing = FeedbackReview.of(selection.failures, emptyList())
            },
            onOpenHistory = { opId -> onRouteChange(route.openHistory(opId)) },
            onDismiss = { reviewing = null },
        ))
    }
    val feedbackActions = FeedbackActions(
        onCopy = results::copyReceived,
        onOpenHistory = { opId -> onRouteChange(route.openHistory(opId)) },
        launchers = FeedbackLaunchers(
            context = activityContext,
            resources = localizedResources,
            onLaunched = { results.onActionLaunched(entry) },
            onFailure = { message ->
                results.postFeedback(
                    ActionFeedback(id = 0L, message = localizedResources.getString(message), isError = true),
                )
            },
        ),
        onOpenDiagnostics = openDiagnostics,
        onDismiss = { results.dismiss(entry) },
        review = results.review?.let { selection ->
            FeedbackReviewAction(selection) { if (results.feedback === entry) reviewing = selection }
        },
    )
    FeedbackTimeout(activeFeedback, feedbackActions) { results.expire(entry) }

    val saveableStateHolder = rememberSaveableStateHolder()
    val feedbackBottomClearance by rustMotion(routePlan[11].toFloat(), track = 11)

    var managingDevices by rememberSaveable { mutableStateOf(false) }
    var deviceRequest by remember(route) { mutableStateOf(false) }
    LensPrimaryHost(route.primaryTab(managingDevices), effectiveDark, settings, select = { tab ->
        when (tab) {
            LensCommand.Devices -> if (route == AppRoute.Home) deviceRequest = true else {
                managingDevices = false
                onRouteChange(AppRoute.Home)
            }
            LensCommand.History -> onRouteChange(AppRoute.Home.openHistory())
            LensCommand.Settings -> onRouteChange(AppRoute.Settings)
            else -> Unit
        }
    }) {
        RustTransition(route, AppRoute::stateKey, AppRoute::depth,
            tabIndex = { it.primaryTab(managingDevices)?.tabIndex }) { current ->
            val isCurrentScreen = current.stateKey() == route.stateKey()
            // RustTransition already blocks pointer, key and accessibility input on exit.
            saveableStateHolder.SaveableStateProvider(current.stateKey()) {
                when (current) {
                    AppRoute.Home -> HomeScreen(
                        graph = graph,
                        manageDevices = managingDevices,
                        onManageDevices = { managingDevices = it },
                        requestDevices = deviceRequest && isCurrentScreen,
                        onDevicesRequested = { deviceRequest = false },
                        onOpenRecent = { opId -> onRouteChange(current.openHistory(opId)) },
                        isDarkTheme = effectiveDark,
                        isCurrentRoute = isCurrentScreen,
                        feedback = activeFeedback.takeIf { route == AppRoute.Home },
                        feedbackActions = feedbackActions,
                        settings = settings,
                        deviceStoreState = deviceStoreState,
                        onRetryDeviceLoad = { graph.retryDeviceLoad() },
                        inboxStatus = graph.islandInbox.state.collectAsState().value,
                        onInboxSelect = graph.islandInbox::select,
                        activeTransfers = activeTransfers,
                        backgroundRequests = graph.transferRegistry.backgroundRequests.collectAsState().value.values,
                        actions = actions,
                        onPostFeedback = results::postFeedback,
                        pendingCopyCount = results.interruptedCopies.size,
                        nextDiagnosticOpId = graph.diagnostics::nextOperationId,
                        filePickers = filePickers,
                        onToggleBrightness = {
                            val next = if (effectiveDark) ThemePreference.LIGHT else ThemePreference.DARK
                            settingsStore.updateThemePreference(next)
                        },
                        onSelectColorSeed = settingsStore::updateColorSeed,
                        onEnableDynamicColor = { settingsStore.updateUseDynamicColor(true) },
                        onReviewCopies = { reviewing = FeedbackReview.of(emptyList(), results.interruptedCopies) },
                        onOpenHistory = { onRouteChange(current.openHistory()) },
                        onOpenSettings = { onRouteChange(AppRoute.Settings) },
                        onOpenBackup = { onRouteChange(AppRoute.Backup(AppRoute.Home)) },
                        onOpenDiagnostics = { onRouteChange(current.openDiagnostics(it)) },
                        onOpenDeviceSort = { onRouteChange(AppRoute.DeviceSort) },
                        onOpenDeviceSettings = { deviceId -> onRouteChange(AppRoute.DeviceSettings(deviceId)) },
                        onOpenTextComposer = { deviceId -> onRouteChange(AppRoute.TextComposer(deviceId)) },
                        onOpenClipboardSync = { deviceId -> onRouteChange(AppRoute.ClipboardSync(deviceId)) },
                        onDiscoverDevice = { graph.deviceOperations.discoverDevice() },
                        onPairDeviceAt = { endpoint -> graph.deviceOperations.pairDeviceAt(endpoint) },
                        onCreateFromMatch = { outcome, autoSelect, customName, existing ->
                            graph.deviceOperations.createProfileFromMatch(
                                outcome = outcome,
                                autoSelect = autoSelect,
                                customName = customName,
                                updateExistingDevice = existing,
                            )
                        },
                        onSaveDevice = { profile -> graph.deviceOperations.saveDeviceAsync(profile) },
                        onDeleteDevice = { deviceId -> graph.deviceOperations.deleteDeviceAsync(deviceId) },
                        onToggleDeviceExpanded = { deviceId, expanded ->
                            graph.deviceOperations.toggleDeviceExpanded(deviceId, expanded)
                        },
                        onCancelTransfer = graph.transferRegistry::cancelTransfer,
                    )

                    is AppRoute.Backup -> {
                        val activeSession = visibleBinding(current, isCurrentScreen, backupSession)
                        if (activeSession != null) {
                            BackupScreen(
                                session = activeSession,
                                isCurrentRoute = isCurrentScreen,
                                deviceStoreState = deviceStoreState,
                                settings = settings,
                                onOpenDiagnostics = { onRouteChange(current.openDiagnostics(it)) },
                                onReturnHome = if (current.returnPage == AppRoute.Home) {
                                    { onRouteChange(AppRoute.Home) }
                                } else {
                                    null
                                },
                                onBack = { onRouteChange(current.parent()) },
                            )
                        }
                    }

                    AppRoute.Settings -> SettingsScreen(
                        shortcuts = shortcuts,
                        settings = settings,
                        devices = devices,
                        startupMetrics = startupMetrics,
                        recordedEventCount = graph.diagnostics.recordedCount(),
                        onBack = { onRouteChange(current.parent()) },
                        onOpenBackup = { onRouteChange(AppRoute.Backup(AppRoute.Settings)) },
                        onLocalDeviceNameChanged = settingsStore::updateLocalDeviceName,
                        onVpnRoutingChanged = settingsStore::updateVpnRouting,
                        onFileSaveTreeChanged = settingsStore::updateFileSaveTreeUri,
                        onImageSaveTreeChanged = settingsStore::updateImageSaveTreeUri,
                        onFilePickerPreferenceChanged = settingsStore::updateFilePickerPreference,
                        onPullSyncTargetChanged = settingsStore::updatePullSyncTarget,
                        onEnableTransferNotifications = {
                            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                                !settingsStore.settings.value.notificationPermissionPrompted
                            ) {
                                settingsStore.markNotificationPermissionPrompted()
                                onRequestNotificationPermission()
                            } else {
                                onOpenNotificationSettings()
                            }
                        },
                        onLanguageChanged = settingsStore::updateAppLanguage,
                        onFollowSystemThemeChanged = { followSystem ->
                            val next = when {
                                followSystem -> ThemePreference.FOLLOW_SYSTEM
                                effectiveDark -> ThemePreference.DARK
                                else -> ThemePreference.LIGHT
                            }
                            settingsStore.updateThemePreference(next)
                        },
                        onDynamicColorChanged = settingsStore::updateUseDynamicColor,
                        onHistoryMaxDaysChanged = settingsStore::updateHistoryMaxDays,
                        onHistoryMaxCountChanged = settingsStore::updateHistoryMaxCount,
                        onOpenHistory = { onRouteChange(current.openHistory()) },
                        onDiagnosticLevelChanged = settingsStore::updateDiagnosticMinLevel,
                        onOpenDiagnostics = { onRouteChange(current.openDiagnostics()) },
                        onPostFeedback = results::postFeedback,
                        nextDiagnosticOpId = graph.diagnostics::nextOperationId,
                        onRecordPickerFailure = { purpose, opId, err ->
                            recordPickerDiagnostic(
                                graph = graph,
                                event = PickerDiagnosticEvent(
                                    level = DiagnosticLevel.ERROR,
                                    event = "ui.folder_picker.launch_failed",
                                    opId = opId,
                                    errorKind = FilePickerLaunchCoordinator.classifyLaunchError(err),
                                    fields = mapOf(
                                        "purpose" to purpose,
                                        "action" to Intent.ACTION_OPEN_DOCUMENT_TREE,
                                        "errorType" to err::class.java.simpleName,
                                        "errorMessage" to (err.message ?: "no message"),
                                    ),
                                ),
                            )
                        },
                    )

                    is AppRoute.Diagnostics -> DiagnosticsScreen(
                        recorder = graph.diagnostics,
                        startupMetrics = startupMetrics,
                        devices = devices,
                        pendingQuery = current.pendingQuery.takeIf { route == current },
                        onQueryConsumed = { onRouteChange(current.copy(pendingQuery = null)) },
                        onBack = { onRouteChange(current.parent()) },
                        onCopyEvent = { text ->
                            graph.clipboardBridge.writeText("WindSend Diagnostics", text)
                        },
                        onExportBundle = onExportDiagnostics,
                        onExportFilteredBundle = onExportFilteredDiagnostics,
                    )

                    AppRoute.DeviceSort -> AndroidView(
                        modifier = Modifier.fillMaxSize().background(surface.surface).safeDrawingPadding(),
                        factory = { DeviceSortScreen(it, localizedResources, surface) },
                        update = { page ->
                            page.bind(devices, settings.pullSyncTarget, isCurrentScreen,
                                onBack = { onRouteChange(current.parent()) },
                                onConfirm = { graph.deviceOperations.reorderDevicesAsync(it) })
                        },
                    )

                    is AppRoute.TransferHistory -> HistoryScreen(
                        repository = graph.transferHistory,
                        diagnostics = graph.diagnostics,
                        isCurrentRoute = route == current,
                        incomingOpId = current.incomingOpId,
                        onIncomingRequestConsumed = { onRouteChange(current.copy(incomingOpId = null)) },
                        settings = settings,
                        devices = devices,
                        onRecordActionFailure = { deviceId, opId, err ->
                            recordUiFailure(graph, "ui.history_resend.failed", deviceId, opId, err)
                        },
                        onRecordLoadFailure = { opId, err ->
                            recordUiFailure(graph, "ui.history_query.failed", deviceId = null, opId = opId, err = err)
                        },
                        onIncomingCopied = results::onHistoryCopied,
                        onCopyDownload = { opId, item ->
                            graph.copyRecovery.withCopyClaim(opId) { at -> graph.localCopy.publishSavedItem(item, at) }
                        },
                        onCopyText = { text, opId ->
                            graph.clipboardBridge.writeText("WindSend", text, opId)
                        },
                        onCopyImage = { uri, fileName, mimeType ->
                            graph.clipboardBridge.writeImageFromUri(uri, fileName, mimeType) != null
                        },
                        onSendTextToDevice = { deviceId, text ->
                            graph.deviceOperations.sendTextToDevice(deviceId, text)
                        },
                        onUploadFilesToDevice = { deviceId, uris, uriAccess ->
                            graph.startFileUpload(
                                deviceId = deviceId,
                                uris = uris,
                                uriAccess = uriAccess,
                            )
                        },
                        onPostFeedback = results::postFeedback,
                        onOpenDiagnostics = { onRouteChange(current.openDiagnostics(it)) },
                        onBack = { onRouteChange(current.parent()) },
                    )

                    is AppRoute.DeviceSettings -> DeviceSettingsScreen(
                        shortcuts = shortcuts,
                        device = devices.firstOrNull { it.id == current.deviceId },
                        existingDevices = devices,
                        nextDiagnosticOpId = graph.diagnostics::nextOperationId,
                        onRecordActionFailure = { deviceId, opId, err ->
                            recordUiFailure(graph, "ui.relay_push.failed", deviceId, opId, err)
                        },
                        onOpenDiagnostics = { onRouteChange(current.openDiagnostics(it)) },
                        onBack = { onRouteChange(current.parent()) },
                        onUpdateDevice = { deviceId, transform ->
                            graph.deviceOperations.updateDeviceAsync(deviceId, transform)
                        },
                        onOpenCertificateDetail = { deviceId ->
                            onRouteChange(AppRoute.CertificateDetail(deviceId))
                        },
                        onTestRelay = { host, port, secret, cached ->
                            graph.deviceOperations.testRelayConnection(host, port, secret, cached)
                        },
                        onPushRelayConfig = { draft ->
                            graph.deviceOperations.pushRelayConfigToDevice(draft)
                        },
                    )

                    is AppRoute.CertificateDetail -> AndroidView(
                        modifier = Modifier.fillMaxSize().background(surface.surface).safeDrawingPadding(),
                        factory = { CertificateDetailScreen(it, localizedResources, surface) },
                        update = { page ->
                            page.bind(devices.firstOrNull { it.id == current.deviceId }, isCurrentScreen,
                                onBack = { onRouteChange(current.parent()) },
                                onSaveCertificate = { device, pem ->
                                    graph.deviceOperations.updateDeviceAsync(device.id) {
                                        it.copy(trustedCertificatePem = pem)
                                    }
                                })
                        },
                    )

                    is AppRoute.TextComposer -> TextComposerScreen(
                        drafts = composerDrafts,
                        isCurrentRoute = isCurrentScreen,
                        feedback = activeFeedback.takeIf { route == current },
                        feedbackActions = feedbackActions,
                        onNoClipboardText = {
                            results.postFeedback(
                                ActionFeedback(
                                    id = 0L,
                                    message = localizedResources.getString(R.string.text_composer_no_clipboard_text),
                                    isError = true,
                                ),
                            )
                        },
                        device = devices.firstOrNull { it.id == current.deviceId },
                        nextDiagnosticOpId = graph.diagnostics::nextOperationId,
                        onRecordSendFailure = { deviceId, opId, err ->
                            recordUiFailure(graph, "ui.text_composer.failed", deviceId, opId, err)
                        },
                        onOpenDiagnostics = { onRouteChange(current.openDiagnostics(it)) },
                        onBack = { onRouteChange(current.parent()) },
                        onSendText = { deviceId, text ->
                            graph.deviceOperations.sendTextToDevice(deviceId, text)
                        },
                    )

                    is AppRoute.ClipboardSync -> {
                        val controller = visibleBinding(current, isCurrentScreen, frame.sync)
                        if (controller == null && current == route && routePlan[8] != 0) return@SaveableStateProvider
                        ClipboardSyncScreen(
                            controller = controller,
                            settings = settings,
                            isCurrentRoute = current == route,
                            onBack = { onRouteChange(current.parent()) },
                            onOpenDiagnostics = { onRouteChange(current.openDiagnostics(it)) },
                            onPostFeedback = results::postFeedback,
                        )
                    }
                }
            }
        }

        if (routePlan[5] != 0) {
            ActionFeedbackBar(
                feedback = activeFeedback,
                actions = feedbackActions,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .imePadding()
                    .padding(bottom = feedbackBottomClearance.dp),
            )
        }
    }
}

// History can also cover a running sync, recovery or diagnostics screen. These
// nested visits keep their original back stack and do not take over the tab bar.
internal fun AppRoute.primaryTab(managingDevices: Boolean): LensCommand? = when (this) {
    AppRoute.Home -> if (managingDevices) null else LensCommand.Devices
    AppRoute.Settings -> LensCommand.Settings
    is AppRoute.TransferHistory -> if (returnRoute == AppRoute.Home || returnRoute == AppRoute.Settings)
        LensCommand.History else null
    else -> null
}

@Composable
internal fun LensPrimaryHost(
    selected: LensCommand?,
    dark: Boolean,
    settings: AppUiSettings,
    select: (LensCommand) -> Unit,
    content: @Composable BoxScope.() -> Unit,
) {
    val configuration = LocalConfiguration.current
    val tint = if (settings.useDynamicColor || settings.colorSeed != com.doraemon.windsend.ui.theme.AppColorSeed.BASELINE)
        MaterialTheme.colorScheme.primary else LensBlue
    val c = remember(dark, tint) { LensColors(dark, tint) }
    val shell = if (selected == null) Modifier else Modifier.lensField(c)
        .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom))
    // The bar owns one persistent composition, outside both transitioning pages and peer keys.
    Column(Modifier.fillMaxSize().then(shell)) {
        Box(Modifier.weight(1f).fillMaxSize().clipToBounds()) { content() }
        if (selected != null) {
            Box(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
                LensNavigation(c, selected, configuration.screenHeightDp < 680,
                    if (configuration.screenWidthDp < 355) 15.dp else 20.dp) {
                    if (it != selected || it == LensCommand.Devices) select(it)
                }
            }
        }
    }
}

private fun recordUiFailure(
    graph: AppGraph,
    event: String,
    deviceId: String?,
    opId: String?,
    err: Throwable,
) {
    graph.diagnostics.record(
        level = DiagnosticLevel.ERROR,
        stage = DiagnosticStage.UI,
        event = event,
        opId = opId?.takeIf { it.isNotBlank() },
        deviceId = deviceId?.takeIf { it.isNotBlank() },
        errorKind = classifyErrorKind(err),
        fields = buildMap { putFailureDetails(err) },
    )
}

internal fun recordPickerDiagnostic(
    graph: AppGraph,
    event: PickerDiagnosticEvent,
) {
    graph.diagnostics.record(
        level = event.level,
        stage = DiagnosticStage.UI,
        event = event.event,
        opId = event.opId?.takeIf { it.isNotBlank() },
        deviceId = event.deviceId?.takeIf { it.isNotBlank() },
        errorKind = event.errorKind,
        fields = event.fields,
    )
}

private class OutgoingSessionRef<T>(var value: T? = null)

/** Exit animations can only draw a binding previously committed for this
 * route. They cannot acquire the incoming peer, archive or picker. */
@Composable
private fun <T : Any> visibleBinding(route: AppRoute, visible: Boolean, binding: T?): T? {
    val last = remember(route) { OutgoingSessionRef<T>() }
    if (!visible) return last.value
    SideEffect { last.value = binding }
    return binding
}
