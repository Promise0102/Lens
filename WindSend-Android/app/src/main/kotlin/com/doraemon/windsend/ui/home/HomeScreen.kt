package com.doraemon.windsend.ui.home

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import kotlin.math.roundToInt
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.rust.confirmationPrompt
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.DeviceButton
import com.doraemon.windsend.ui.rust.Body
import com.doraemon.windsend.ui.rust.HomeCommand
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.sync.canReceiveIslandFiles
import androidx.compose.ui.graphics.toArgb
import androidx.compose.foundation.layout.width
import com.doraemon.windsend.ui.rust.HomeTree
import android.os.Build
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.RetainedEffect
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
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
import com.doraemon.windsend.ui.theme.AppColorSeed

/**
 * High-frequency primary surface modeled directly after WindSend's existing home shell:
 * TopAppBar + immediate Device List canvas (pull-to-refresh swaps clipboard) + Add Device FAB.
 *
 * Diagnostics, save-directory customization, and device configuration stay tucked behind dedicated
 * screens so low-frequency controls never crowd the primary Copy / Push / Transfer workflow.
 */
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
        UiAction(item.role, resources.getString(description)) { run(item) }
    }
    val menu = if (isCurrentRoute) popup else null
    val choices = when (menu) {
        HomeCommand.Palette -> tree.colors.map { (index, selected) ->
            val seed = AppColorSeed.entries.getOrNull(index)
            val label = resources.getString(seed?.labelRes ?: R.string.color_seed_dynamic)
            val role = if (seed == null) "system" else "seed$index"
            UiAction(role, label, !selected) {
                if (popup == menu) {
                    popup = null
                    if (seed == null) onEnableDynamicColor() else onSelectColorSeed(seed)
                }
            }
        }
        HomeCommand.More -> tree.menu.map { item ->
            val label = when (item) {
                HomeCommand.Settings -> resources.getString(R.string.home_menu_settings)
                HomeCommand.Sort -> resources.getString(R.string.home_menu_sort)
                HomeCommand.History -> resources.getString(R.string.home_menu_history)
                HomeCommand.Copies -> resources.getQuantityString(R.plurals.feedback_review_copies,
                    pendingCopyCount, pendingCopyCount)
                HomeCommand.About -> resources.getString(R.string.home_menu_about)
                else -> error("Unexpected overflow action")
            }
            UiAction(item.role, label) { if (popup == menu) run(item) }
        }
        else -> emptyList()
    }
    val swatches = if (menu == HomeCommand.Palette) tree.colors.map { (index, _) ->
        AppColorSeed.entries.getOrNull(index)?.seedColor?.toArgb()?.toString().orEmpty()
    } else List(choices.size) { "" }
    val pullSyncTarget = settings.pullSyncTarget.resolve(devices)
    val transfers = backgroundRequests + activeTransfers.values
    val recipients = transfers.map { it.deviceId }
    val slots = remember(devices, recipients) { TransferSlots(devices.map { it.id }, recipients) }
    val density = LocalDensity.current
    val colors = MaterialTheme.colorScheme
    val bottom = (tree.bottom * density.density).roundToInt()
    val running = pullSyncTarget?.let { actions.runningAction(it.id) }
    key(colors, density, resources.configuration.locales, layoutDirection) {
        AndroidView(
            modifier = Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing),
            factory = { HomeWindow(NativeFeed(it, resources, colors), viewport) },
            update = { window ->
                window.bind(tree, header, isDarkTheme, menu, choices, swatches, { if (popup == menu) popup = null },
                    feedback, feedbackActions, inTitle, run)
                val shown = isCurrentRoute && tree.body == Body.Content
                val host = window.content
                val gesture = host.bind(pullSyncTarget, shown && running == null, shown && running == HomeAction.PULL_SWAP) {
                    pullSyncTarget?.let { actions.start(it, HomeAction.PULL_SWAP) }
                }
                host.list.bind(devices, tree, transfers, slots, bottom, shown, gesture, onCancelTransfer) { device, button, hold ->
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

    options?.let { device ->
        val position = devices.indexOf(device)
        if (!isCurrentRoute || position < 0) {
            SideEffect { options = null }
        } else {
            val controls = tree.rows[position]
            ShowPrompt(resources.deviceActionsPrompt(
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
            ))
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
        ShowPrompt(resources.confirmationPrompt(R.string.device_delete_title,
            resources.getString(R.string.device_delete_message, target.name), R.string.common_delete,
            dismiss = { deletingDevice = null }, destructive = true, owner = target) {
            if (deletingDevice === target) {
                deletingDevice = null
                onDeleteDevice(target.id)
            }
        })
    }

    if (showAboutDialog) {
        ShowPrompt(resources.aboutPrompt(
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
        ))
    }
}
