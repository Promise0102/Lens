package com.doraemon.windsend.ui.home

import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.DeviceButton
import com.doraemon.windsend.ui.rust.Body
import com.doraemon.windsend.ui.rust.HomeCommand
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.sync.canReceiveIslandFiles
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.foundation.layout.width
import com.doraemon.windsend.ui.rust.HomeTree
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustLabelAction
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.RustStatus
import com.doraemon.windsend.ui.rust.UiAction
import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import com.doraemon.windsend.ui.rust.rustScroll
import com.doraemon.windsend.ui.rust.RustDialog
import com.doraemon.windsend.ui.rust.RustDropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import com.doraemon.windsend.ui.rust.RustScaffold
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTopBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.RetainedEffect
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.platform.FileActionLauncher
import com.doraemon.windsend.protocol.client.MatchOutcome
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.transfer.ActiveTransferState
import com.doraemon.windsend.transfer.TransferId
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import com.doraemon.windsend.ui.layout.withoutBottom
import com.doraemon.windsend.ui.theme.AppColorSeed
import com.doraemon.windsend.ui.theme.scaffoldTopBarColors

/**
 * High-frequency primary surface modeled directly after WindSend's existing home shell:
 * TopAppBar + immediate Device List canvas (pull-to-refresh swaps clipboard) + Add Device FAB.
 *
 * Diagnostics, save-directory customization, and device configuration stay tucked behind dedicated
 * screens so low-frequency controls never crowd the primary Copy / Push / Transfer workflow.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HomeScreen(
    isDarkTheme: Boolean,
    isCurrentRoute: Boolean,
    feedback: ActionFeedback?,
    feedbackActions: FeedbackActions,
    settings: AppUiSettings,
    deviceStoreState: DeviceStoreState,
    onRetryDeviceLoad: () -> Unit,
    inboxStatus: com.doraemon.windsend.sync.IslandFileStatus = com.doraemon.windsend.sync.IslandFileStatus(),
    onInboxSelect: (String?) -> Unit = {},
    activeTransfers: Map<String, ActiveTransferState>,
    backgroundRequests: Collection<ActiveTransferState>,
    nextDiagnosticOpId: () -> String,
    actions: MainActionSession,
    onPostFeedback: (ActionFeedback) -> Unit,
    pendingCopyCount: Int,
    filePickers: HomeFilePickers,
    onToggleBrightness: () -> Unit,
    onSelectColorSeed: (AppColorSeed) -> Unit,
    onEnableDynamicColor: () -> Unit,
    onOpenHistory: () -> Unit,
    onReviewCopies: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenBackup: () -> Unit,
    onOpenDiagnostics: (String) -> Unit,
    onOpenDeviceSort: () -> Unit,
    onOpenDeviceSettings: (String) -> Unit,
    onOpenTextComposer: (String) -> Unit,
    onOpenClipboardSync: (String) -> Unit,
    onDiscoverDevice: suspend () -> MatchOutcome,
    onPairDeviceAt: suspend (DeviceEndpoint) -> MatchOutcome,
    onCreateFromMatch: (
        outcome: MatchOutcome,
        autoSelect: Boolean,
        customName: String?,
        updateExistingDevice: DeviceProfile?,
    ) -> DeviceProfile,
    onSaveDevice: (DeviceProfile) -> Unit,
    onDeleteDevice: (String) -> Unit,
    onToggleDeviceExpanded: (String, Boolean) -> Unit,
    onCancelTransfer: (TransferId) -> Unit,
) {
    val context = LocalContext.current
    val layoutDirection = LocalLayoutDirection.current
    val resources = LocalResources.current

    var popup by remember { mutableStateOf<HomeCommand?>(null) }
    var showAboutDialog by remember { mutableStateOf(false) }
    var pairing by retain { mutableStateOf<PairingSession?>(null) }
    var deletingDevice by remember { mutableStateOf<DeviceProfile?>(null) }

    val devices = (deviceStoreState as? DeviceStoreState.Ready)?.devices.orEmpty()

    var options by remember { mutableStateOf<DeviceProfile?>(null) }
    val cursor = rememberSaveable { intArrayOf(0, 0) }
    val viewport = remember(cursor) { DeviceViewport(cursor) }
    val inTitle = devices.isNotEmpty() && homeFeedbackNeedsTitle(viewport, feedback, feedbackActions.review != null)
    val titleFeedback = feedback?.takeIf { inTitle }
    val count = when (deviceStoreState) {
        DeviceStoreState.Failed -> -2
        DeviceStoreState.Loading -> -1
        is DeviceStoreState.Ready -> devices.size
    }
    val width = LocalWindowInfo.current.containerDpSize.width.value.toInt()
    val scale = LocalDensity.current.fontScale
    // One page snapshot for all devices. Keep keys, credentials, clipboard,
    // URIs and any platform actions out of the planner.
    val available = remember(devices) { devices.map { it.canReceiveIslandFiles() } }
    val peers = devices.mapIndexed { index, d ->
        val running = actions.runningAction(d.id)
        val selected = inboxStatus.id == d.id
        (running != null).bit() or ((activeTransfers[d.id] != null).bit() shl 1) or
            (d.actionCopy.bit() shl 2) or (d.actionPasteText.bit() shl 3) or
            (d.actionPasteFile.bit() shl 4) or (available[index].bit() shl 5) or
            (inboxStatus.background.bit() shl 6) or (selected.bit() shl 7) or
            (inboxStatus.retrying.bit() shl 8) or ((selected && inboxStatus.connected).bit() shl 9) or
            ((running == HomeAction.PULL_SWAP).bit() shl 10)
    }
    val tree = remember(count, pendingCopyCount, width, scale, titleFeedback != null, popup,
        settings.colorSeed, settings.useDynamicColor, peers) {
        HomeTree(count, pendingCopyCount, width, scale, titleFeedback != null, popup == HomeCommand.Palette,
            true, Build.VERSION.SDK_INT, AppColorSeed.entries.size, settings.colorSeed.ordinal,
            settings.useDynamicColor, peers)
    }
    val run: (HomeCommand) -> Unit = { command ->
        popup = null
        when (command) {
            HomeCommand.Brightness -> onToggleBrightness()
            HomeCommand.Palette, HomeCommand.More -> popup = command
            HomeCommand.Settings -> onOpenSettings()
            HomeCommand.Sort -> onOpenDeviceSort()
            HomeCommand.History -> onOpenHistory()
            HomeCommand.Copies -> onReviewCopies()
            HomeCommand.About -> showAboutDialog = true
            HomeCommand.Add -> pairing = PairingSession()
            HomeCommand.Retry -> onRetryDeviceLoad()
            HomeCommand.Restore -> onOpenBackup()
            HomeCommand.Diagnostics -> onOpenDiagnostics("devices.load.failed")
        }
    }
    val header = tree.header.map { item ->
        val description = when (item) {
            HomeCommand.Brightness -> R.string.home_toggle_brightness
            HomeCommand.Palette -> R.string.home_select_color
            HomeCommand.History -> R.string.home_menu_history
            HomeCommand.Settings -> R.string.home_menu_settings
            else -> R.string.home_more_options
        }
        UiAction(item.role, stringResource(description)) { run(item) }
    }
    RustScaffold(
        snackbarHost = {
            if (!inTitle) ActionFeedbackBar(feedback, feedbackActions)
        },
        topBar = {
            RustTopBar(
                colors = scaffoldTopBarColors(),
                title = {
                    if (tree.drawHeader) RustPanel("header", stringResource(R.string.app_name), actions = header)
                    else if (titleFeedback == null) RustText(stringResource(R.string.home_title))
                    else FeedbackTitle(titleFeedback, feedbackActions)
                },
                actions = {
                    if (!tree.drawHeader) for (action in header) {
                        val glyph = when (action.role) {
                            "theme" -> if (isDarkTheme) "light_mode" else "dark_mode"
                            "colors" -> "palette"
                            else -> "more"
                        }
                        RustIconButton(onClick = action.tap) { RustIcon(glyph, action.label) }
                    }
                    RustBox {
                        HomeMenu(tree, popup == HomeCommand.Palette, { popup = null }) {
                            tree.colors.map { (index, selected) ->
                                val seed = AppColorSeed.entries.getOrNull(index)
                                val label = stringResource(seed?.labelRes ?: R.string.color_seed_dynamic)
                                val role = if (seed == null) "system" else "seed$index"
                                MenuEntry(UiAction(role, label, !selected) {
                                    popup = null
                                    if (seed == null) onEnableDynamicColor() else onSelectColorSeed(seed)
                                }, seed?.seedColor)
                            }
                        }
                        HomeMenu(tree, popup == HomeCommand.More, { popup = null }) {
                            tree.menu.map { item ->
                                val label = when (item) {
                                    HomeCommand.Settings -> stringResource(R.string.home_menu_settings)
                                    HomeCommand.Sort -> stringResource(R.string.home_menu_sort)
                                    HomeCommand.History -> stringResource(R.string.home_menu_history)
                                    HomeCommand.Copies -> pluralStringResource(R.plurals.feedback_review_copies,
                                        pendingCopyCount, pendingCopyCount)
                                    HomeCommand.About -> stringResource(R.string.home_menu_about)
                                    else -> error("Unexpected overflow action $item")
                                }
                                MenuEntry(UiAction(item.role, label) { run(item) })
                            }
                        }
                    }
                },
            )
        },
        floatingActionButton = {
            if (tree.addSize > 0.dp) RustPanel("plus", modifier = Modifier.size(tree.addSize),
                actions = listOf(UiAction("add", stringResource(R.string.home_add_device)) { run(HomeCommand.Add) }))
        },
    ) { innerPadding ->
        when (tree.body) {
            Body.Loading -> RustBox(Modifier.fillMaxSize().padding(innerPadding))
            Body.Empty, Body.Failed -> HomeStatus(tree, Modifier.fillMaxSize().padding(innerPadding), run)
            Body.Content -> {
                val pullSyncTarget = settings.pullSyncTarget.resolve(devices)
                val transfers = backgroundRequests + activeTransfers.values
                val recipients = transfers.map { it.deviceId }
                val slots = remember(devices, recipients) { TransferSlots(devices.map { it.id }, recipients) }
                val density = LocalDensity.current
                val colors = MaterialTheme.colorScheme
                val bottom = with(density) { (tree.bottom + innerPadding.calculateBottomPadding()).roundToPx() }
                val deviceListContent: @Composable (Modifier, ClipboardPullGesture?) -> Unit = { modifier, gesture ->
                    key(colors, density, resources.configuration.locales, layoutDirection) {
                        AndroidView(
                            modifier = modifier,
                            factory = { viewContext ->
                                val feed = NativeFeed(viewContext, resources, colors)
                                DeviceList(feed, PanelStyle(colors.surface.luminance() < .5f,
                                    feed.accent, density.fontScale, feed.rtl), viewport)
                            },
                            update = { list ->
                                list.bind(devices, tree, transfers, slots, bottom, isCurrentRoute, gesture, onCancelTransfer) { device, button, hold ->
                                    when (button) {
                                        DeviceButton.Header -> if (hold) options = device else onToggleDeviceExpanded(device.id, !device.unfolded)
                                        DeviceButton.More -> options = device
                                        DeviceButton.Compose -> onOpenTextComposer(device.id)
                                        DeviceButton.Connect -> onInboxSelect(device.id.takeUnless { inboxStatus.id == it })
                                        DeviceButton.Retry -> onInboxSelect(device.id)
                                        DeviceButton.Copy -> actions.start(device, HomeAction.COPY)
                                        DeviceButton.Push -> actions.start(device, HomeAction.PUSH)
                                        DeviceButton.Files -> if (hold) filePickers.pickFolder(device.id)
                                            else filePickers.pickFiles(device.id, settings.filePickerPreference)
                                    }
                                }
                            },
                        )
                    }
                }
                val scrollContainerModifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding.withoutBottom(layoutDirection))
                if (pullSyncTarget != null) {
                    ClipboardPullBox(
                        target = pullSyncTarget,
                        runningAction = actions.runningAction(pullSyncTarget.id),
                        onSwap = { actions.start(pullSyncTarget, HomeAction.PULL_SWAP) },
                        modifier = scrollContainerModifier,
                        content = deviceListContent,
                    )
                } else {
                    deviceListContent(scrollContainerModifier, null)
                }
            }
        }
    }

    options?.let { device ->
        val position = devices.indexOf(device)
        if (!isCurrentRoute || position < 0) {
            SideEffect { options = null }
        } else {
            val controls = tree.rows[position]
            DeviceActionsDialog(
                device = device,
                clipboardActionsEnabled = controls.clipboard,
                transferActionsEnabled = controls.transfer,
                onTransferFolder = { filePickers.pickFolder(device.id) },
                onTransferMedia = { filePickers.pickVisualMedia(device.id) },
                onPing = { actions.start(device, HomeAction.PING) },
                onSyncClipboard = { actions.start(device, HomeAction.SWAP) },
                onOpenClipboardSync = { onOpenClipboardSync(device.id) },
                onEdit = { onOpenDeviceSettings(device.id) },
                onDelete = { deletingDevice = device },
                onDismiss = { options = null },
            )
        }
    }

    pairing?.let { session ->
        RetainedEffect(session) { onRetire { session.close() } }
        AddDeviceDialog(
            session = session,
            existingDevices = devices,
            nextDiagnosticOpId = nextDiagnosticOpId,
            onDiscover = onDiscoverDevice,
            onPairAt = onPairDeviceAt,
            onCreateFromMatch = onCreateFromMatch,
            onSaveProfile = { profile ->
                pairing = null
                onSaveDevice(profile)
            },
            onOpenDiagnostics = { opId ->
                pairing = null
                onOpenDiagnostics(opId)
            },
            onDismiss = { pairing = null },
        )
    }

    deletingDevice?.let { target ->
        RustDialog(
            onDismissRequest = { deletingDevice = null },
            title = { RustText(stringResource(R.string.device_delete_title)) },
            text = { RustText(stringResource(R.string.device_delete_message, target.name)) },
            dismissButton = {
                RustLabelAction(stringResource(R.string.common_cancel), onClick = { deletingDevice = null })
            },
            confirmButton = {
                RustLabelAction(
                    label = stringResource(R.string.common_delete),
                    onClick = {
                        deletingDevice = null
                        onDeleteDevice(target.id)
                    },
                )
            },
        )
    }

    if (showAboutDialog) {
        AboutDialog(
            onOpenUrl = { url ->
                if (!FileActionLauncher.openUrl(context, url)) {
                    onPostFeedback(
                        ActionFeedback(
                            id = 0L,
                            message = resources.getString(R.string.about_open_url_failed),
                            isError = true,
                        ),
                    )
                }
            },
            onDismiss = { showAboutDialog = false },
        )
    }
}

private data class MenuEntry(val action: UiAction, val swatch: Color? = null)

@Composable
private fun HomeMenu(
    tree: HomeTree, open: Boolean, dismiss: () -> Unit, entries: @Composable () -> List<MenuEntry>,
) {
    RustDropdownMenu(open, dismiss) {
        val rows = entries()
        RustPanel("home_menu", modifier = Modifier.width(tree.popupWidth),
            fields = rows.map { it.swatch?.toArgb()?.toString().orEmpty() },
            enabled = open, actions = rows.map { it.action })
    }
}

@Composable
private fun HomeStatus(tree: HomeTree, modifier: Modifier, run: (HomeCommand) -> Unit) {
    val buttons = tree.stateActions.map { command ->
        val label = when (command) {
            HomeCommand.Add -> R.string.home_add_device
            HomeCommand.Restore -> R.string.home_restore_from_backup
            HomeCommand.Retry -> R.string.common_retry
            HomeCommand.Diagnostics -> R.string.feedback_action_diagnostics
            else -> error("Unexpected status action $command")
        }
        UiAction(command.role, stringResource(label)) { run(command) }
    }
    RustColumn(
        modifier.rustScroll(rememberScrollState()).padding(horizontal = tree.stateX, vertical = tree.stateY),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        val empty = tree.body == Body.Empty
        val title = if (empty) stringResource(R.string.home_empty_title) else ""
        val body = stringResource(if (empty) R.string.home_empty_body else R.string.err_device_load_failed)
        RustStatus(if (empty) "empty" else "home_error", title,
            body, buttons, Modifier.centeredMaxContentWidth(tree.maxWidth))
    }
}
