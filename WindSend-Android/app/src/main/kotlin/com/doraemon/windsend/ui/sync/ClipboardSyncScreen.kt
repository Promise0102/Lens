package com.doraemon.windsend.ui.sync

import androidx.compose.runtime.key
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.CanvasTool
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustScaffold
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTopBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import com.doraemon.windsend.R
import com.doraemon.windsend.sync.ClipboardSyncController
import com.doraemon.windsend.sync.ClipboardSyncTimelineItem
import androidx.compose.ui.platform.LocalContext
import com.doraemon.windsend.sync.LumaLinkService
import com.doraemon.windsend.sync.ManualTextSendOutcome
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.history.InlineModalFeedback
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import com.doraemon.windsend.ui.layout.withoutBottom
import kotlinx.coroutines.launch

/**
 * Dedicated continuous clipboard sync session page (`subscribeClipboard` v1, Phase 1).
 *
 * Strictly lazy and zero-permission: observes foreground clipboard events while resumed, catches
 * up automatically on returning from other apps, and leaves Home's high-frequency paths untouched.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ClipboardSyncScreen(
    controller: ClipboardSyncController?,
    settings: AppUiSettings,
    isCurrentRoute: Boolean,
    onBack: () -> Unit,
    onOpenDiagnostics: (query: String) -> Unit,
    onPostFeedback: (ActionFeedback) -> Unit,
) {
    if (controller == null) {
        MissingSyncDeviceScaffold(onBack = onBack)
        return
    }

    val state by controller.uiState.collectAsState()
    val resources = LocalResources.current
    val layoutDirection = LocalLayoutDirection.current
    val scope = rememberCoroutineScope()
    val viewport = rememberSaveable(state.deviceId, saver = syncPosition) { SyncViewport() }

    var draftText by rememberSaveable(state.deviceId) { mutableStateOf("") }
    var revision by remember(state.deviceId) { mutableLongStateOf(0L) }
    var isSendingManualText by remember(controller, state.sessionId) { mutableStateOf(false) }
    val active by rememberUpdatedState(if (isCurrentRoute) controller else null)
    var preview by remember(controller) { mutableStateOf<SyncTarget?>(null) }
    var modalFeedbackSeq by remember { mutableLongStateOf(0L) }
    var modalFeedback by remember { mutableStateOf<InlineModalFeedback?>(null) }

    val diagnostic = state.lastDiagnosticOpId ?: state.sessionId
    val context = LocalContext.current
    val background by controller.background.collectAsState()
    val connected by controller.islandConnected.collectAsState()
    var notifications by remember(controller) { mutableStateOf(LumaLinkService.canNotify(context)) }
    var pending by remember(controller) { mutableStateOf<LinkConsent?>(null) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        notifications = LumaLinkService.canNotify(context)
    }
    val surface = remember(state.phase, isCurrentRoute, background, connected, notifications,
        pending, isSendingManualText, diagnostic.isNotBlank()) {
        SyncSurface.build(state.phase, isCurrentRoute, background, connected, notifications,
            pending != null, isSendingManualText, diagnostic.isNotBlank())
    }
    LaunchedEffect(controller, surface.revoked, isCurrentRoute, state.sessionId, state.phase) {
        if (surface.revoked && !LumaLinkService.canNotify(context)) controller.endBackground()
        if (pending?.valid(controller.uiState.value, isCurrentRoute, controller.background.value) == false) {
            pending = null
        }
    }
    // Resolve all slots against one immutable snapshot. Long-lived actions
    // are checked again against the controller at the point of use.
    val items = state.timeline
    val metadata = remember(items, state.sessionId) { timelineMetadata(items, state.sessionId) }
    val scene = remember(metadata, state.phase, state.pendingOutboundCount, state.outboundAckUpTo, diagnostic.isNotBlank()) {
        TimelineScene(state, diagnostic.isNotBlank(), metadata)
    }

    LaunchedEffect(preview, items, state.sessionId, isCurrentRoute) {
        if (preview?.available(state, isCurrentRoute) == false) {
            preview = null
            modalFeedback = null
        }
    }

    fun showModalFeedback(message: String, isError: Boolean = false) {
        modalFeedbackSeq += 1L
        modalFeedback = InlineModalFeedback(
            id = modalFeedbackSeq,
            message = message,
            isError = isError,
        )
    }

    fun transfer(item: ClipboardSyncTimelineItem.EventItem, save: Boolean, sheet: SyncTarget? = null) {
        val target = sheet ?: SyncTarget(state, item)
        scope.launch {
            if (!target.available(controller.uiState.value, active === controller)) return@launch
            val (message, failed) = if (save) {
                val saved = controller.saveImageItem(item)
                if (saved == null) resources.getString(R.string.sync_image_save_failed) to true
                else resources.getString(R.string.sync_image_saved, saved.displayName) to false
            } else {
                val ok = controller.copyTimelineItem(item)
                resources.getString(when {
                    item.isImage && ok -> R.string.history_copied_image
                    item.isImage -> R.string.history_copy_image_failed
                    ok -> R.string.history_copied_text
                    else -> R.string.sync_clipboard_write_failed
                }) to !ok
            }
            if (!target.available(controller.uiState.value, active === controller)) return@launch
            if (sheet == null) onPostFeedback(ActionFeedback(id = 0L, message = message, isError = failed))
            else if (preview === sheet) showModalFeedback(message, failed)
        }
    }

    val statusDotColor = resolveStatusDotColor(surface.tint)
    val phaseLabel = ClipboardSyncFormatting.formatPhaseLabel(resources, state.phase, state.transportMode)

    fun submitManualText() {
        val rawDraft = draftText
        val text = rawDraft.trim()
        if (text.isEmpty() || !surface.send || isSendingManualText || active !== controller) return
        val request = DraftRequest(state, revision)
        isSendingManualText = true
        scope.launch {
            try {
                if (!request.current(controller.uiState.value, active === controller)) return@launch
                val outcome = controller.sendManualText(text)
                if (!request.current(controller.uiState.value, active === controller)) return@launch
                when (outcome) {
                    is ManualTextSendOutcome.Sent -> {
                        if (request.canClear(controller.uiState.value, active === controller, revision)) {
                            draftText = ""
                        }
                        if (!outcome.mirroredToLocalClipboard) {
                            onPostFeedback(
                                ActionFeedback(
                                    id = 0L,
                                    message = resources.getString(R.string.sync_manual_sent_local_clipboard_skipped),
                                    isError = false,
                                ),
                            )
                        }
                    }

                    ManualTextSendOutcome.Empty -> Unit

                    ManualTextSendOutcome.SessionNotRunning -> {
                        onPostFeedback(
                            ActionFeedback(
                                id = 0L,
                                message = resources.getString(R.string.sync_session_not_running),
                                isError = true,
                            ),
                        )
                    }

                    is ManualTextSendOutcome.Rejected -> {
                        onPostFeedback(
                            ActionFeedback(
                                id = 0L,
                                message = ClipboardSyncFormatting.formatRejection(resources, outcome.kind),
                                isError = true,
                            ),
                        )
                    }
                }
            } finally {
                isSendingManualText = false
            }
        }
    }

    fun triggerCurrentClipboardPush() {
        if (!surface.send || isSendingManualText || active !== controller) return
        val request = DraftRequest(state, revision)
        scope.launch {
            if (!request.current(controller.uiState.value, active === controller)) return@launch
            val outcome = controller.sendCurrentClipboard()
            if (!request.current(controller.uiState.value, active === controller)) return@launch
            val (msg, isError) = ClipboardSyncFormatting.formatManualPushFeedback(resources, outcome)
            onPostFeedback(ActionFeedback(id = 0L, message = msg, isError = isError))
        }
    }

    RustScaffold(
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        topBar = {
            RustTopBar(
                navigationIcon = {
                    CanvasTool("back", stringResource(R.string.common_back), onClick = onBack)
                },
                title = {
                    RustColumn {
                        RustText(
                            text = stringResource(R.string.sync_title),
                            style = MaterialTheme.typography.titleMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        RustRow(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            RustBox(
                                modifier = Modifier
                                    .size(8.dp)
                                    .clip(CircleShape)
                                    .rustChrome(Chrome.Page, fill = statusDotColor),
                            )
                            RustText(
                                text = "${state.deviceName} · $phaseLabel",
                                style = MaterialTheme.typography.bodySmall,
                                color = statusDotColor,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                },
                actions = {
                    RustIconButton(
                        enabled = surface.diagnose,
                        onClick = {
                            if (active !== controller) return@RustIconButton
                            val query = state.sessionId.ifBlank { state.lastDiagnosticOpId.orEmpty() }
                            onOpenDiagnostics(query)
                        },
                    ) {
                        RustIcon(
                            glyph = "bug_report",
                            contentDescription = stringResource(R.string.feedback_action_diagnostics),
                        )
                    }
                    RustPanel("switch", modifier = Modifier.padding(end = 12.dp).size(56.dp, 48.dp),
                        open = state.isRunning,
                        actions = listOf(UiAction("main", stringResource(R.string.sync_title), enabled = surface.toggle) {
                            if (active === controller && controller.uiState.value.sessionId == state.sessionId) {
                                controller.toggleRunning(!state.isRunning)
                            }
                        }))
                },
            )
        },
    ) { innerPadding ->
        RustColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding.withoutBottom(layoutDirection))
                .imePadding(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            LumaLinkToggle(controller, state, isCurrentRoute, surface, background, { pending },
                onPending = { pending = it }, onNotificationAccess = { notifications = it })
            RustBox(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .rustChrome(Chrome.Page, fill = MaterialTheme.colorScheme.surfaceContainerLowest),
                contentAlignment = Alignment.TopCenter,
            ) {
                val palette = MaterialTheme.colorScheme
                key(controller, resources, palette.surface, palette.primary, palette.onSurface) {
                    AndroidView(
                        modifier = Modifier.centeredMaxContentWidth(scene.width).fillMaxSize(),
                        factory = { SyncList(NativeFeed(it, resources, palette), scope, viewport) },
                        update = { list ->
                            list.bind(state, scene, settings, isCurrentRoute, SyncActions(
                                current = { controller.uiState.value },
                                diagnostic = onOpenDiagnostics,
                                reconnect = controller::reconnectNow,
                                send = ::triggerCurrentClipboardPush,
                                preview = { preview = it },
                                copy = { transfer(it, save = false) },
                                save = { transfer(it, save = true) },
                                delete = { controller.removeTimelineItem(it.id) },
                            ))
                        },
                    )
                }
            }

            key(state.deviceId) {
                SyncComposerBar(
                    draftText = draftText,
                    sending = isSendingManualText,
                    isRunning = surface.edit,
                    onDraftChanged = { revision++; draftText = it },
                    onSendCurrentClipboard = ::triggerCurrentClipboardPush,
                    onSendManualText = ::submitManualText,
                )
            }
        }
    }

    preview?.takeIf { it.available(state, isCurrentRoute) }?.let { target ->
        ClipboardSyncImagePreviewDialog(
            item = target.item,
            inlineFeedback = modalFeedback,
            onDismissInlineFeedback = { modalFeedback = null },
            onCopyImage = { if (preview === target) transfer(target.item, false, target) },
            onSaveImage = { if (preview === target) transfer(target.item, true, target) },
            onDismiss = {
                if (preview === target) {
                    preview = null
                    modalFeedback = null
                }
            },
        )
    }
}

private val syncPosition = listSaver<SyncViewport, Int>(
    save = { listOf(it.first, it.top, it.distance, it.idle.bit()) },
    restore = { SyncViewport(it[0], it[1], it[2], it[3] != 0) },
)

@Composable
internal fun SyncComposerBar(
    draftText: String,
    isRunning: Boolean,
    onDraftChanged: (String) -> Unit,
    onSendCurrentClipboard: () -> Unit,
    onSendManualText: () -> Unit,
    sending: Boolean = false,
) {
    val resources = LocalResources.current
    val palette = MaterialTheme.colorScheme
    val selection = rememberSaveable { intArrayOf(-1, -1) }
    val native = remember { arrayOfNulls<SyncComposer>(1) }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { native[0]?.blur() }
    key(resources, palette.surface, palette.primary, palette.onSurface) {
        AndroidView(
            modifier = Modifier.navigationBarsPadding().centeredMaxContentWidth(),
            factory = { SyncComposer(NativeFeed(it, resources, palette), selection).also { bar -> native[0] = bar } },
            onRelease = {
                if (native[0] === it) native[0] = null
                it.release()
            },
            update = {
                it.bind(draftText, isRunning, sending, onDraftChanged, onSendCurrentClipboard, onSendManualText)
            },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MissingSyncDeviceScaffold(onBack: () -> Unit) {
    RustScaffold(
        topBar = {
            RustTopBar(
                navigationIcon = {
                    CanvasTool("back", stringResource(R.string.common_back), onClick = onBack)
                },
                title = { RustText(stringResource(R.string.sync_title)) },
            )
        },
    ) { innerPadding ->
        RustBox(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding),
            contentAlignment = Alignment.Center,
        ) {
            RustText(
                text = stringResource(R.string.device_settings_missing),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun resolveStatusDotColor(tint: Int): Color {
    val isDarkSurface = MaterialTheme.colorScheme.surface.luminance() < 0.5f
    return when (tint) {
        1 -> if (isDarkSurface) STATUS_ACTIVE_GREEN_DARK else STATUS_ACTIVE_GREEN_LIGHT
        2 -> if (isDarkSurface) STATUS_CONNECTING_AMBER_DARK else STATUS_CONNECTING_AMBER_LIGHT
        0 -> MaterialTheme.colorScheme.onSurfaceVariant
        else -> MaterialTheme.colorScheme.error
    }
}

private val STATUS_ACTIVE_GREEN_LIGHT = Color(0xFF2E7D32)
private val STATUS_ACTIVE_GREEN_DARK = Color(0xFF66BB6A)
private val STATUS_CONNECTING_AMBER_LIGHT = Color(0xFFEF6C00)
private val STATUS_CONNECTING_AMBER_DARK = Color(0xFFFFB74D)
