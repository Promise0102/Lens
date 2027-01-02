package com.doraemon.windsend.ui.home

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.ui.device.deviceAddressLabel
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
import com.doraemon.windsend.ui.rust.HomeTree
import android.os.Build
import androidx.compose.foundation.layout.fillMaxSize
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
import androidx.compose.ui.res.stringResource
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

// The main dashboard and all-devices view share one Rust action plan.
// Permission and clipboard sessions are still owned by the original routes.
@Composable
internal fun HomeScreen(
    graph: AppGraph,
    manageDevices: Boolean,
    onManageDevices: (Boolean) -> Unit,
    requestDevices: Boolean,
    onDevicesRequested: () -> Unit,
    onOpenRecent: (String?) -> Unit,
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
    val inTitle = manageDevices && devices.isNotEmpty() && homeFeedbackNeedsTitle(viewport, feedback, feedbackActions.review != null)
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
    val running = pullSyncTarget?.let { actions.runningAction(it.id) }
    val accent = if (settings.useDynamicColor || settings.colorSeed != AppColorSeed.BASELINE)
        colors.primary else LensBlue
    val lens = remember(isDarkTheme, accent) { LensColors(isDarkTheme, accent) }
    var selecting by remember { mutableStateOf(false) }
    var receiveFrom by remember { mutableStateOf<DeviceProfile?>(null) }
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    val peer = devices.firstOrNull { it.id == chosen }
        ?: devices.firstOrNull { it.id == inboxStatus.id }
        ?: devices.firstOrNull()
    val row = if (peer == null) null else tree.rows[devices.indexOf(peer)]
    val summary = if (peer == null || row == null) null else LensPeer(
        name = peer.name,
        address = deviceAddressLabel(resources, peer),
        state = row.state,
        canSend = (DeviceButton.Files to true) in row.buttons,
        canReceive = (DeviceButton.Copy to true) in row.buttons || row.state != 0,
        canConnect = (DeviceButton.Connect to true) in row.buttons,
        canRetry = (DeviceButton.Retry to true) in row.buttons,
        foreground = row.selected && !inboxStatus.background,
    )
    // Reset all pending UI actions when the actual peer changes, even if the
    // replacement has the same display name. Only its ID is saveable.
    val currentPeer by rememberUpdatedState(peer.takeIf { isCurrentRoute })
    fun valid(device: DeviceProfile): Boolean {
        val now = currentPeer ?: return false
        return now == device && graph.deviceRepository.findById(device.id) == device
    }
    fun select(device: DeviceProfile) {
        selecting = false
        if (!isCurrentRoute || graph.deviceRepository.findById(device.id) != device) return
        chosen = device.id
        val inbox = graph.islandInbox.state.value
        if (!inbox.background && inbox.id != device.id && device.canReceiveIslandFiles()) onInboxSelect(device.id)
    }
    // A saved pull target is explicit authorization for that computer only.
    // Changing the dashboard selection must not redirect clipboard exchange.
    val dashboardPull = pullSyncTarget?.takeIf { it.id == peer?.id }
    val visible = isCurrentRoute && !manageDevices
    // Both the dashboard and the advanced device menu must preserve the current
    // background session until its owner explicitly stops it.
    var otherOwner by remember(isCurrentRoute, inboxStatus.id, inboxStatus.background) { mutableStateOf<String?>(null) }
    fun openSync(id: String) {
        if (!isCurrentRoute || graph.deviceRepository.findById(id) == null) return
        val live = graph.islandInbox.state.value
        if (!live.background || live.id == id) onOpenClipboardSync(id)
        else otherOwner = live.id
    }
    otherOwner?.let { id ->
        ShowPrompt(resources.confirmationPrompt(
            R.string.lens_sync_other_title, resources.getString(R.string.lens_sync_other_message),
            R.string.lens_sync_manage, dismiss = { otherOwner = null }, owner = id,
        ) {
            val live = graph.islandInbox.state.value
            if (otherOwner == id && live.background && live.id == id) openSync(id)
            otherOwner = null
        })
    }
    val sync = rememberLensSync(graph, peer, visible, ::openSync)
    // Keep the file rows intact for the short time that Home is sliding out.
    val recent = rememberLensRecent(graph.transferHistory, settings, !manageDevices)
    val open: (LensCommand) -> Unit = command@{ cmd ->
        if (!visible) return@command
        when (cmd) {
            LensCommand.Devices -> if (devices.isEmpty()) run(HomeCommand.Add) else selecting = true
            LensCommand.Add -> run(HomeCommand.Add)
            LensCommand.Theme -> run(HomeCommand.Brightness)
            LensCommand.Manage -> run(HomeCommand.More)
            LensCommand.Palette -> run(HomeCommand.Palette)
            LensCommand.History -> run(HomeCommand.History)
            LensCommand.Settings -> run(HomeCommand.Settings)
            LensCommand.Reload -> run(HomeCommand.Retry)
            LensCommand.Restore -> run(HomeCommand.Restore)
            LensCommand.Diagnostics -> run(HomeCommand.Diagnostics)
            else -> {
                val target = peer?.takeIf { valid(it) } ?: return@command
                when (cmd) {
                    LensCommand.Options -> options = target
                    LensCommand.Connect -> {
                        val inbox = graph.islandInbox.state.value
                        if (!inbox.background && (inbox.id == target.id) == row?.selected)
                            onInboxSelect(target.id.takeUnless { it == inbox.id })
                    }
                    LensCommand.Retry -> if (!graph.islandInbox.state.value.background) onInboxSelect(target.id)
                    LensCommand.Send, LensCommand.Folder -> if (summary?.canSend == true) {
                        if (cmd == LensCommand.Folder) filePickers.pickFolder(target.id)
                        else filePickers.pickFiles(target.id, settings.filePickerPreference)
                    }
                    LensCommand.Receive -> receiveFrom = target
                    LensCommand.Background -> sync.onBackground()
                    LensCommand.Clipboard -> sync.onClipboard()
                }
            }
        }
    }
    if (requestDevices && visible) {
        androidx.compose.runtime.LaunchedEffect(Unit) {
            onDevicesRequested()
            open(LensCommand.Devices)
        }
    }
    if (manageDevices) {
        BackHandler(isCurrentRoute && menu == null) { onManageDevices(false) }
        Column(Modifier.fillMaxSize().background(colors.surface).windowInsetsPadding(WindowInsets.safeDrawing)) {
            Text(lensText("‹  返回 Lens", "‹  Back to Lens"), color = colors.onSurface,
                modifier = Modifier.clickable { onManageDevices(false) }.padding(horizontal = 20.dp, vertical = 12.dp))
            Box(Modifier.fillMaxWidth().weight(1f)) {
                val bottom = (tree.bottom * density.density).roundToInt()
                key(colors, density, resources.configuration.locales, layoutDirection) {
                    AndroidView(
                        modifier = Modifier.fillMaxSize(),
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
            }
        }
    } else {
        key(peer?.id) {
            LensHomePage(
                dark = isDarkTheme, body = tree.body, peer = summary, sync = sync, recent = recent, accent = accent,
                active = visible, onCommand = open,
                onRecent = { item ->
                    if (visible) onOpenRecent(item.opId.takeIf { item.incoming && it.isNotBlank() })
                },
                transfers = {
                    for (transfer in transfers) key(transfer.transferId) {
                        ActiveFile(lens, transfer) { id ->
                            if (visible && transfers.any { it.transferId == id }) onCancelTransfer(id)
                        }
                    }
                },
                feedback = {
                    if (visible && feedback != null) ActionFeedbackBar(feedback, feedbackActions)
                },
                pullHost = { content ->
                    LensPull(
                        target = dashboardPull, enabled = visible && running == null,
                        busy = visible && running == HomeAction.PULL_SWAP,
                        onSwap = {
                            if (dashboardPull != null && valid(dashboardPull))
                                actions.start(dashboardPull, HomeAction.PULL_SWAP)
                        }, content = content,
                    )
                },
            )
        }
        if (visible && selecting) LensDevicePicker(
            lens, devices, peer?.id, select = ::select,
            edit = {
                selecting = false
                if (graph.deviceRepository.findById(it.id) == it) onOpenDeviceSettings(it.id)
            },
            add = { selecting = false; run(HomeCommand.Add) },
            manage = { selecting = false; onManageDevices(true) },
            dismiss = { selecting = false },
        )
        if (menu != null) {
            val palette = menu == HomeCommand.Palette
            val entries = if (palette) choices else buildList {
                add(UiAction("devices", lensText("管理设备与快捷操作", "Manage devices")) {
                    popup = null; onManageDevices(true)
                })
                add(UiAction("theme", resources.getString(R.string.home_select_color)) { run(HomeCommand.Palette) })
                if (peer != null && row != null) {
                    if (peer.actionPasteText) {
                        add(UiAction("push", lensText("推送手机剪贴板", "Push phone clipboard"), row.clipboard) {
                            popup = null
                            if (valid(peer)) actions.start(peer, HomeAction.PUSH)
                        })
                    }
                    add(UiAction("text", resources.getString(R.string.device_action_quick_text), row.clipboard) {
                        popup = null
                        if (valid(peer)) onOpenTextComposer(peer.id)
                    })
                }
                addAll(choices)
            }
            LensMenu(lens, if (palette) resources.getString(R.string.home_select_color) else "Lens",
                entries, if (palette) swatches else emptyList(), palette) { popup = null }
        }
        receiveFrom?.let { device ->
            if (!visible || device != peer || row == null || summary == null) {
                SideEffect { receiveFrom = null }
            } else {
                val close = { receiveFrom = null }
                LensDialog(lens, lensText("接收文件", "Receive files"), close) {
                    if (row.state != 0) {
                        SheetOption(lens,
                            if (row.connected) lensText("已连接 · " + device.name, "Connected · " + device.name)
                            else lensText("从灵动岛接收", "Receive from Lens"),
                            when {
                                row.connected -> lensText("在电脑上拖入文件，选择这台手机即可。", "Drop files on Lens and choose this phone.")
                                row.state == 4 -> lensText("其他设备正在后台互联。", "Another computer is linked.")
                                row.state == 2 -> lensText("点此重试。请检查电脑互联及端口 6780。", "Retry. Check Lens and port 6780.")
                                else -> lensText("连接电脑，保持应用在前台即可接收文件。", "Connect and keep Lens open to receive files.")
                            }, Mark.Laptop, enabled = summary.canConnect || row.connected,
                        ) {
                            close()
                            if (!row.connected && valid(device) && !graph.islandInbox.state.value.background)
                                onInboxSelect(device.id)
                        }
                    }
                    if (device.actionCopy) SheetOption(lens,
                        lensText("读取电脑剪贴板", "Get from PC clipboard"),
                        lensText("在电脑上复制文件或文本，再点此接收。", "Copy files or text on the computer first."),
                        Mark.Clipboard, enabled = row.clipboard,
                    ) { close(); if (valid(device)) actions.start(device, HomeAction.COPY) }
                    SheetOption(lens, stringResource(R.string.home_menu_history), glyph = Mark.Transfer) {
                        close(); onOpenHistory()
                    }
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
            ShowPrompt(resources.deviceActionsPrompt(
                device = device,
                clipboardActionsEnabled = controls.clipboard,
                transferActionsEnabled = controls.transfer,
                onTransferFolder = { filePickers.pickFolder(device.id) },
                onTransferMedia = { filePickers.pickVisualMedia(device.id) },
                onPing = { actions.start(device, HomeAction.PING) },
                onSyncClipboard = { actions.start(device, HomeAction.SWAP) },
                onOpenClipboardSync = { openSync(device.id) },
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

    if (showAboutDialog && isCurrentRoute) {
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
