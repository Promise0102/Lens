package com.doraemon.windsend.ui.backup

import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.rust.RustUi
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.graphics.luminance
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustCard
import com.doraemon.windsend.ui.rust.RustSurface
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustLabelAction
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.add
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import com.doraemon.windsend.ui.rust.RustRing
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.platform.FilePickerLaunchCoordinator
import com.doraemon.windsend.platform.GuardedPickerAttemptOutcome
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import kotlinx.coroutines.delay
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale

@Composable
internal fun BackupScreen(
    session: BackupSession,
    isCurrentRoute: Boolean,
    deviceStoreState: DeviceStoreState,
    settings: AppUiSettings,
    onOpenDiagnostics: (String) -> Unit,
    onReturnHome: (() -> Unit)? = null,
    onBack: () -> Unit,
) {
    val openDocument = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        session.open(uri?.toString())
    }
    val openContentFallback = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        session.open(uri?.toString())
    }
    val readyDevices = (deviceStoreState as? DeviceStoreState.Ready)?.devices
    val exportableDeviceCount = readyDevices?.size ?: 0
    val step = session.step
    val progress = session.progress
    val selected = session.isIncludeDevicesSelected(exportableDeviceCount > 0)
    val page = RustUi.page(72, intArrayOf(
        when (step) {
            BackupStep.Start -> 0
            is BackupStep.Save -> 1
            is BackupStep.Unlock -> 2
            is BackupStep.Review -> 3
        },
        isCurrentRoute.bit(), session.isWorking.bit(), session.isAwaitingSavePicker.bit(),
        (session.notice != null).bit(), (deviceStoreState is DeviceStoreState.Failed).bit(), exportableDeviceCount,
        selected.bit(), session.includeSettings.bit(), session.encrypt.bit(), session.exportPassword.isNotBlank().bit(),
        session.exportConfirmation.isNotEmpty().bit(), (session.exportPassword == session.exportConfirmation).bit(),
        session.unlockPassword.isNotBlank().bit(),
    ))
    val review = page[6] == 3
    val busy = page[3] != 0
    val back = {
        when (page[0]) {
            0 -> Unit
            1 -> session.cancelSave()
            2 -> session.reset()
            else -> onBack()
        }
    }
    BackHandler(enabled = page[1] != 0, onBack = back)

    var showSaveCancelAction by remember(step, page[5]) { mutableStateOf(false) }
    LaunchedEffect(step, page[5]) {
        if (page[5] > 0) {
            delay(page[5].toLong())
            showSaveCancelAction = true
        }
    }

    SavePicker(session, (step as? BackupStep.Save)?.pickerKey?.takeIf { page[2] != 0 })

    fun openArchive() {
        if (session.step !== BackupStep.Start || session.isWorking || page[9] == 0) return
        val outcome = FilePickerLaunchCoordinator.launchGuarded(
            primary = { openDocument.launch(arrayOf("*/*")) },
            fallback = { openContentFallback.launch("*/*") },
        )
        when (outcome) {
            is GuardedPickerAttemptOutcome.Launched -> if (outcome.usedFallback) {
                session.pickerFallback(Intent.ACTION_GET_CONTENT, outcome.fallbackError)
            }
            is GuardedPickerAttemptOutcome.Failed -> session.pickerFailed(outcome.error)
        }
    }

    val resources = LocalResources.current
    val colors = MaterialTheme.colorScheme
    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    RustColumn(
        Modifier.fillMaxSize().rustChrome(Chrome.Page, fill = colors.background)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .imePadding(),
    ) {
        RustPanel("toolbar", stringResource(if (review) R.string.backup_review else R.string.backup_title),
            actions = listOf(UiAction("back", stringResource(R.string.common_back), isCurrentRoute && page[0] != 0, tap = back)))
        RustBox(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            if (review) {
                RestorePreview(step as BackupStep.Review, deviceStoreState, settings, page[9] != 0) { plan ->
                    if (session.step === step && !session.isWorking) session.confirm(plan)
                }
            } else {
                val scroll = rememberSaveable((step as? BackupStep.Unlock)?.opId) { intArrayOf(0) }
                val padding = backupListContentInsets(
                    BACKUP_LIST_CONTENT_PADDING, WindowInsets.navigationBars, WindowInsets.ime,
                ).asPaddingValues()
                val bottom = with(density) { padding.calculateBottomPadding().roundToPx() }
                // Keep the same editors and cursor while waiting for a destination.
                // Each unlock request gets a fresh editor, never the export field.
                key(session, step as? BackupStep.Unlock, colors, density, layoutDirection, resources.configuration.locales) {
                    AndroidView(
                        factory = { context ->
                            val feed = NativeFeed(context, resources, colors)
                            BackupFormWindow(feed, PanelStyle(colors.surface.luminance() < .5f,
                                feed.accent, density.fontScale, feed.rtl), scroll)
                        },
                        modifier = Modifier.centeredMaxContentWidth().fillMaxHeight(),
                        onRelease = { it.release() },
                        update = { window ->
                            window.bind(session, page, exportableDeviceCount, deviceStoreState is DeviceStoreState.Failed,
                                bottom, ::openArchive, onOpenDiagnostics, onReturnHome)
                        },
                    )
                }
            }

            if (busy) {
                RustSurface(
                    modifier = Modifier
                        .fillMaxSize()
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        ),
                    color = MaterialTheme.colorScheme.scrim.copy(alpha = BUSY_SCRIM_ALPHA),
                ) {
                    RustBox(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        RustCard(shadowElevation = 2.dp) {
                            RustColumn(
                                modifier = Modifier.padding(horizontal = 28.dp, vertical = 24.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(16.dp),
                            ) {
                                RustRing()
                                RustText(stringResource(progress ?: R.string.backup_destination))
                                if (showSaveCancelAction) {
                                    RustLabelAction(stringResource(R.string.common_cancel), onClick = {
                                        if (session.step === step && isCurrentRoute) session.cancelSave()
                                    })
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (isCurrentRoute) {
        session.error?.let { err ->
            ShowPrompt(Prompt(session::dismissError, message = resources.getString(err.messageRes),
                owner = err, actions = buildList {
                    err.opId?.let { opId ->
                        add(UiAction("plain", resources.getString(R.string.feedback_action_diagnostics)) {
                            if (session.error === err) {
                                session.dismissError()
                                onOpenDiagnostics(opId)
                            }
                        })
                    }
                    add(UiAction("filled", resources.getString(R.string.common_close), tap = session::dismissError))
                }))
        }
    }
}

// A single launcher can deliver a cancelled request after a later export has been
// prepared. Keep a separate registration until each result arrives. Only opaque IDs
// are saved; callbacks never capture an export buffer, a password or a destination.
@Composable
private fun SavePicker(session: BackupSession, current: String?) {
    val registry = checkNotNull(LocalActivityResultRegistryOwner.current).activityResultRegistry
    var outstanding by rememberSaveable { mutableStateOf(arrayListOf<String>()) }
    val keys = if (current == null || current in outstanding) outstanding else outstanding + current
    for (id in keys) key(id) {
        DisposableEffect(registry, session, id) {
            val launcher = registry.register(
                "backup.create.$id",
                ActivityResultContracts.CreateDocument("application/json"),
            ) { uri ->
                if (id in outstanding) {
                    outstanding = ArrayList(outstanding - id)
                    session.save(uri?.toString(), id)
                }
            }
            val step = session.step as? BackupStep.Save
            if (step?.pickerKey == id && id !in outstanding && session.consumeSavePickerLaunch(step)) {
                outstanding = ArrayList(outstanding + id)
                val date = LocalDateTime.now().format(BACKUP_FILE_DATE_FORMATTER)
                val result = FilePickerLaunchCoordinator.launchGuarded(
                    primary = { launcher.launch("WindSend-$date.json") },
                )
                if (result is GuardedPickerAttemptOutcome.Failed) {
                    outstanding = ArrayList(outstanding - id)
                    session.pickerFailed(result.error)
                }
            }
            onDispose { launcher.unregister() }
        }
    }
}

private const val BUSY_SCRIM_ALPHA: Float = 0.32f
private val BACKUP_LIST_CONTENT_PADDING: Dp = 16.dp
private val BACKUP_FILE_DATE_FORMATTER: DateTimeFormatter =
    DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss", Locale.ROOT)

internal data class PlainBackupWarning(
    @param:StringRes val messageRes: Int,
    val containsSecrets: Boolean,
)

internal fun plainBackupWarningOrNull(
    includeDevices: Boolean,
    includeSettings: Boolean,
): PlainBackupWarning? {
    val plan = RustUi.page(44, intArrayOf(0, includeDevices.bit(), includeSettings.bit()))
    val message = when (plan[0]) {
        1 -> R.string.backup_plain_warning
        2 -> R.string.backup_plain_devices_warning
        3 -> R.string.backup_plain_settings_warning
        else -> return null
    }
    return PlainBackupWarning(message, containsSecrets = plan[1] != 0)
}

internal sealed interface BackupNoticeAction {
    data class OpenDiagnostics(val opId: String) : BackupNoticeAction
    data object ReturnHome : BackupNoticeAction
}

internal fun resolveBackupNoticeAction(
    notice: BackupNotice,
    hasReturnHomeAction: Boolean,
): BackupNoticeAction? {
    if (notice !is BackupNotice.Restored) return null
    val trace = notice.opId?.takeIf { it.isNotBlank() }
    return when (RustUi.page(31, intArrayOf(notice.isWarning.bit(), (trace != null).bit(), hasReturnHomeAction.bit()))[0]) {
        1 -> BackupNoticeAction.OpenDiagnostics(checkNotNull(trace))
        2 -> BackupNoticeAction.ReturnHome
        else -> null
    }
}

// The outer container already applies imePadding(), so the scroll list only reserves the portion
// of the bottom navigation bar not covered by the IME (avoiding stacked navBar + IME tail space
// while still gliding edge-to-edge behind the translucent gesture bar when the keyboard is hidden).
internal fun backupListContentInsets(
    basePadding: Dp,
    navigationBars: WindowInsets,
    ime: WindowInsets,
): WindowInsets = WindowInsets(
    left = basePadding,
    top = basePadding,
    right = basePadding,
    bottom = basePadding,
).add(
    navigationBars.only(WindowInsetsSides.Bottom).exclude(ime),
)
