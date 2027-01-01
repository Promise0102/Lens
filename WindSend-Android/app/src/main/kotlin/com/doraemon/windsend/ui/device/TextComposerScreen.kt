package com.doraemon.windsend.ui.device

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustSurface
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.platform.UserErrorMessageMapper
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.home.ActionFeedbackBar
import com.doraemon.windsend.ui.home.FeedbackActions
import com.doraemon.windsend.ui.home.FeedbackTitle
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
internal fun TextComposerScreen(
    drafts: ComposerDrafts,
    isCurrentRoute: Boolean,
    feedback: ActionFeedback?,
    feedbackActions: FeedbackActions,
    onNoClipboardText: () -> Unit,
    device: DeviceProfile?,
    nextDiagnosticOpId: () -> String,
    onRecordSendFailure: (deviceId: String, opId: String, err: Throwable) -> Unit,
    onOpenDiagnostics: (String) -> Unit,
    onBack: () -> Unit,
    onSendText: suspend (String, String) -> Unit,
) {
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    if (device == null) {
        MissingDevice(R.string.device_action_quick_text, onBack) { ActionFeedbackBar(feedback, feedbackActions) }
        return
    }

    val composerState = remember(device.id, drafts) { TextComposerState(device.id, drafts) }
    val visible = rememberUpdatedState(isCurrentRoute)

    fun send() {
        if (!visible.value) return
        val payload = composerState.startSend() ?: return
        val opId = nextDiagnosticOpId()
        scope.launch(DiagnosticOperationContext(opId)) {
            try {
                onSendText(device.id, payload)
                composerState.onSendSucceeded(payload)
            } catch (err: CancellationException) {
                throw err
            } catch (err: Throwable) {
                if (err !is ProtocolException) {
                    onRecordSendFailure(device.id, opId, err)
                }
                composerState.onSendFailed(
                    errorMessage = UserErrorMessageMapper.formatThrowable(resources, err),
                    opId = opId,
                )
            }
        }
    }

    fun paste() {
        if (!visible.value) return
        scope.launch {
            // Read only on an explicit tap. A file or image URI must never become draft text.
            val clip = try {
                clipboard.getClipEntry()?.clipData
            } catch (_: SecurityException) {
                null
            }
            val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
            if (!visible.value) return@launch
            if (text.isNullOrEmpty()) {
                onNoClipboardText()
            } else {
                composerState.paste(text)
            }
        }
    }

    RustSurface(Modifier.fillMaxSize()) {
        // Only the space remaining after the keyboard and cutouts can host a second toolbar.
        BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
            val status = composerState.sendState
            val failure = status as? ComposerSendState.Failed
            val kind = when (status) {
                ComposerSendState.Idle -> 0
                ComposerSendState.Sending -> 1
                ComposerSendState.Sent -> 2
                is ComposerSendState.Failed -> 3
            }
            val density = LocalDensity.current
            val scale = density.fontScale
            val colors = MaterialTheme.colorScheme
            val style = PanelStyle(colors.surface.luminance() < .5f, colors.primary.toArgb(), scale,
                LocalLayoutDirection.current == LayoutDirection.Rtl)
            val hasText = composerState.characterCount > 0
            val page = remember(maxWidth, maxHeight, scale, feedback != null, kind, hasText) {
                RustUi.page(74, intArrayOf(maxWidth.value.toInt(), maxHeight.value.toInt(),
                    (scale * 1000).toInt(), (feedback != null).bit(), kind, hasText.bit()))
            }
            val compact = page[0] != 0
            val split = page[1] != 0
            val controls = DraftControls(resources, style, page, isCurrentRoute, composerState, ::paste, ::send)
            val font = MaterialTheme.typography.bodyLarge
            RustColumn(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
                RustRow(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    AndroidView(factory = { PanelView(it) }, modifier = Modifier.weight(1f),
                        update = { controls.head(it, device, onBack, onOpenDiagnostics) })
                    if (split && feedback != null) RustBox(Modifier.weight(.84f)) { FeedbackTitle(feedback, feedbackActions) }
                }
                // Keep one IME connection and selection while resizing around the keyboard.
                RustColumn(Modifier.centeredMaxContentWidth().weight(1f)) {
                    key(composerState) {
                        AndroidView(
                            modifier = Modifier.weight(1f).fillMaxWidth()
                                .padding(horizontal = 20.dp, vertical = if (compact) 4.dp else 16.dp),
                            factory = { DraftEditor(it, composerState) },
                            onRelease = { it.release() },
                            update = { editor ->
                                editor.bind(isCurrentRoute, colors.onSurface.toArgb(), colors.outline.toArgb(),
                                    colors.primary.toArgb(), colors.primary.copy(alpha = .4f).toArgb(),
                                    with(density) { font.fontSize.toPx() }, font.letterSpacing.value / font.fontSize.value,
                                    with(density) { font.lineHeight.roundToPx() }, resources.getString(R.string.quick_text_placeholder))
                            },
                        )
                    }
                    if (!split) ActionFeedbackBar(feedback, feedbackActions)
                    if (page[3] != 0 && failure != null) {
                        RustPanel("summary", failure.message, error = true, actions = listOf(UiAction("diagnostics",
                            stringResource(R.string.feedback_action_diagnostics), isCurrentRoute) {
                            if (composerState.sendState === failure) onOpenDiagnostics(failure.opId)
                        }))
                    }
                }
                if (!compact) AndroidView(factory = { PanelView(it) }, modifier = Modifier.centeredMaxContentWidth(),
                    update = { controls.footer(it) })
            }
        }
    }
}

@Composable
internal fun MissingDevice(title: Int, onBack: () -> Unit, feedback: @Composable () -> Unit = {}) {
    RustSurface(Modifier.fillMaxSize()) {
        RustColumn(Modifier.fillMaxSize().safeDrawingPadding()) {
            RustPanel("toolbar", stringResource(title), actions = listOf(UiAction("back",
                stringResource(R.string.common_back), tap = onBack)))
            RustText(stringResource(R.string.device_settings_missing), Modifier.weight(1f).padding(24.dp))
            feedback()
        }
    }
}
