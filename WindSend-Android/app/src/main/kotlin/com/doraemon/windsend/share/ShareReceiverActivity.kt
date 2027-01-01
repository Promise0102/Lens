package com.doraemon.windsend.share

import android.content.Intent
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.addCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.doOnPreDraw
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.lifecycleScope
import com.doraemon.windsend.MainActivity
import com.doraemon.windsend.R
import com.doraemon.windsend.WindSendApplication
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.runtime.EntryPoint
import com.doraemon.windsend.transfer.TransferForegroundService
import com.doraemon.windsend.transfer.TransferHandle
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import com.doraemon.windsend.ui.rust.RustOverlayWindow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** The activity owns URI grants, the session owns the send and only the
 * display generation changes on a configuration event. Old view callbacks
 * lose their lease immediately, even while the Activity is stopped. */
internal class ShareWindow(private val state: StateFlow<ShareSessionState>) {
    val generation = MutableStateFlow(Any())

    fun configurationChanged() {
        if (state.value is ShareSheetState) generation.value = Any()
    }

    fun accepts(version: Any, model: Any): Boolean =
        version === generation.value && model is ShareSheetState && state.value === model
}

/**
 * Lightweight translucent Activity handling Android `ACTION_SEND` and `ACTION_SEND_MULTIPLE`.
 *
 * Valid shortcuts and ordinary single-device shares bypass the picker. The Activity must keep
 * its temporary URI grants alive until the handoff to [TransferForegroundService] is accepted.
 */
class ShareReceiverActivity : ComponentActivity() {
    private lateinit var graph: AppGraph
    private lateinit var session: ShareSession

    override fun onCreate(savedInstanceState: Bundle?) {
        val intentNanos = System.nanoTime()
        val startedMs = SystemClock.elapsedRealtime()
        super.onCreate(savedInstanceState)
        suppressActivityOpenTransition()
        enableEdgeToEdge()

        graph = (application as WindSendApplication).appGraph
        val factory = shareViewModelFactory(graph, intent, savedInstanceState, intentNanos)
        val owner = ViewModelProvider.create(this, factory)[ShareViewModel::class]
        val launch = graph.launches.begin(EntryPoint.SHARE, startedMs, savedInstanceState != null, owner.session?.shareOpId)
        window.decorView.doOnPreDraw { launch.onPreDraw() }
        session = owner.session ?: run {
            Toast.makeText(this, getString(R.string.share_empty_payload), Toast.LENGTH_SHORT).show()
            finishImmediately()
            return
        }
        // A send can complete between two windows. The next window observes the terminal state
        // immediately, without holding a callback to the destroyed Activity.
        lifecycleScope.launch {
            val completion = session.state.filterIsInstance<ShareSessionState.Completed>().first()
            if (!isFinishing && !isChangingConfigurations) completeAndFinish(completion.sentTo)
        }
        if (isFinishing) return
        onBackPressedDispatcher.addCallback(this) { dismissWithAnimation() }
        val display = ShareWindow(session.state)
        addOnConfigurationChangedListener { display.configurationChanged() }
        fun sheet(version: Any) = RustOverlayWindow(this, sheet = true).apply {
            isCurrent = { !isFinishing && lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED) &&
                display.accepts(version, it) }
        }
        var rendered = display.generation.value
        var overlay = sheet(rendered)
        setContentView(overlay)
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                var dark: Boolean? = null
                val frames = combine(session.state, graph.settings, graph.activeTransfers) { state, settings, transfers ->
                    val sending = state as? ShareSheetState.Sending
                    val upload = sending?.phase as? ShareSendPhase.Uploading
                    val active = if (sending == null || upload == null) null else
                        transfers[sending.device.id]?.takeIf { it.transferId == upload.handle.transferId }
                    Triple(state, settings, active)
                }.distinctUntilChanged { a, b -> a.first === b.first && a.second == b.second && a.third == b.third }
                combine(frames, display.generation) { frame, version -> frame to version }.collect { (frame, version) ->
                    val (state, settings, active) = frame
                    if (isFinishing || state is ShareSessionState.Completed) return@collect
                    if (state is ShareSessionState.Closed) {
                        overlay.hide { if (!isFinishing) finishImmediately() }
                        return@collect
                    }
                    if (!display.accepts(version, state)) return@collect
                    if (version !== rendered) {
                        // Recreate the view, never the Activity: a restart here
                        // could lose temporary grants or restart a pending send.
                        val next = sheet(version)
                        next.restoreViewport(overlay, state)
                        overlay = next
                        rendered = version
                        setContentView(next)
                        dark = null
                    }
                    val resources = overlay.theme(settings)
                    if (dark != overlay.dark) {
                        dark = overlay.dark
                        val nav = if (overlay.dark) SystemBarStyle.dark(AndroidColor.TRANSPARENT)
                            else SystemBarStyle.light(AndroidColor.TRANSPARENT, AndroidColor.TRANSPARENT)
                        enableEdgeToEdge(statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT), navigationBarStyle = nav)
                    }
                    overlay.showShare(resources, state as ShareSheetState, session.payload, active,
                        session::select, session::retry, session::switchDevice,
                        onBackground = { handoffActiveShareToBackground(showToast = true) },
                        onOpenApp = {
                            openMainApp(ShareCloseReason.OPEN_APP,
                                Intent(this@ShareReceiverActivity, MainActivity::class.java)
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP))
                        },
                        onDiagnostics = { opId ->
                            openMainApp(ShareCloseReason.DIAGNOSTICS,
                                MainActivity.createDiagnosticsIntent(this@ShareReceiverActivity, opId))
                        },
                        onDismiss = ::dismissWithAnimation,
                    )
                }
            }
        }
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (!::session.isInitialized) return
        // If the user presses Home or switches apps mid-upload, seamlessly transfer content://
        // read permissions to TransferForegroundService and hand off completion notifications so
        // lazy multi-file uploads never hit SecurityException or finish silently.
        if (!handoffActiveShareToBackground(showToast = false)) {
            graph.transferForegroundController.onUserLeavingForeground()
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        if (::session.isInitialized) outState.putString(ShareViewModel.STATE_KEY, session.checkpoint().encode())
        super.onSaveInstanceState(outState)
    }

    private fun handoffActiveShareToBackground(showToast: Boolean): Boolean {
        val accepted = session.handoff { device, handle, files ->
            promoteAndTrack(device, handle, files, showToast)
        }
        if (accepted) finishImmediately()
        return accepted
    }

    private fun promoteAndTrack(
        device: DeviceProfile,
        handle: TransferHandle,
        filesPayload: SharedPayload.Files,
        showToast: Boolean,
    ): Boolean {
        if (graph.activeTransfers.value[device.id]?.transferId != handle.transferId) {
            return false
        }

        // Transfer temporary URI read permissions to TransferForegroundService BEFORE finishing
        // this Activity. If Android refuses FGS promotion, keep the sheet alive so content://
        // grants stay valid until the upload completes rather than crashing with SecurityException.
        val promoted = graph.transferForegroundController.promoteForBackgroundHandoff(
            transferId = handle.transferId,
            reason = if (showToast) "share_background_handoff" else "share_user_leave_handoff",
        )
        if (!promoted) {
            val stillActive = graph.activeTransfers.value.containsKey(device.id)
            if (showToast && stillActive) {
                Toast.makeText(
                    applicationContext,
                    getString(R.string.share_background_handoff_failed),
                    Toast.LENGTH_SHORT,
                ).show()
            }
            return false
        }

        graph.trackBackgroundShareUpload(
            handle = handle,
            deviceId = device.id,
            deviceName = device.name,
            companionText = filesPayload.companionText,
        )
        if (showToast) {
            Toast.makeText(
                applicationContext,
                getString(R.string.share_continuing_in_background, device.name),
                Toast.LENGTH_SHORT,
            ).show()
        }
        return true
    }

    private fun completeAndFinish(device: DeviceProfile?) {
        if (device != null) {
            Toast.makeText(
                applicationContext,
                getString(R.string.share_sent_to, device.name),
                Toast.LENGTH_SHORT,
            ).show()
        }
        finishImmediately()
    }

    private fun dismissWithAnimation() {
        // Cancel work immediately. Only the translucent window waits for the sheet to exit.
        if (!isFinishing) session.close(ShareCloseReason.DISMISS)
    }

    private fun openMainApp(reason: ShareCloseReason, intent: Intent) {
        if (!session.close(reason)) return
        startActivity(intent)
        finishImmediately()
    }

    private fun finishImmediately() {
        finish()
        suppressActivityCloseTransition()
    }

    private fun suppressActivityOpenTransition() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            overrideActivityTransition(OVERRIDE_TRANSITION_OPEN, 0, 0)
        } else {
            @Suppress("DEPRECATION")
            overridePendingTransition(0, 0)
        }
    }

    private fun suppressActivityCloseTransition() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            overrideActivityTransition(OVERRIDE_TRANSITION_CLOSE, 0, 0)
        } else {
            @Suppress("DEPRECATION")
            overridePendingTransition(0, 0)
        }
    }
}
