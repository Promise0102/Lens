package com.doraemon.windsend.shortcut

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.SystemClock
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.doOnPreDraw
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.doraemon.windsend.MainActivity
import com.doraemon.windsend.R
import com.doraemon.windsend.WindSendApplication
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.transfer.TransferDirection
import com.doraemon.windsend.ui.feedback.FeedbackLaunchers
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.doraemon.windsend.ui.rust.RustOverlayWindow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

class ClipboardShortcutActivity : ComponentActivity() {
    private lateinit var session: ShortcutSession
    private val graph get() = (application as WindSendApplication).appGraph

    override fun onCreate(savedInstanceState: Bundle?) {
        val started = SystemClock.elapsedRealtime()
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // A configuration change reuses the ViewModel. A restored task after process death
        // cannot know whether a push committed, so only a fresh tap may send again.
        val factory = viewModelFactory {
            initializer {
                val launch = if (savedInstanceState == null) ShortcutLaunch.parse(intent) else null
                ShortcutViewModel(graph, launch, applicationContext::warnBackgroundUnavailable)
            }
        }
        session = ViewModelProvider.create(this, factory)[ShortcutViewModel::class].session ?: return finish()
        val launch = graph.launches.begin(session.launch.entryPoint, started, savedInstanceState != null, session.launchOpId)
        window.decorView.doOnPreDraw { launch.onPreDraw() }
        onBackPressedDispatcher.addCallback(this) { dismiss() }
        val overlay = RustOverlayWindow(this)
        overlay.isCurrent = { !isFinishing && session.state.value === it }
        setContentView(overlay)
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                combine(session.state, graph.settings, graph.activeTransfers) { state, settings, transfers ->
                    val active = (state as? ShortcutState.Transferring)?.let { operation ->
                        transfers[operation.device.id]?.takeIf { it.transferId == operation.owner.handle.transferId }
                    }
                    Triple(state, settings, active)
                }.distinctUntilChanged().collectLatest { (state, settings, active) ->
                    if (state == ShortcutState.Closed || state == ShortcutState.Background) {
                        finish()
                        return@collectLatest
                    }
                    val resources = overlay.theme(settings)
                    val feedback = (state as? ShortcutState.Finished)?.let {
                        ShortcutFeedback(it.result, settings.saveDirectories)
                    }
                    overlay.showShortcut(
                        resources, session.shortcut, state, active, session::select, session::retry, feedback,
                        FeedbackLaunchers(this@ClipboardShortcutActivity, resources, ::dismiss, ::toast),
                        onCopy = { session.copySaved(graph.localCopy::publish) },
                        onBackground = { handoff(HandoffTrigger.USER_REQUEST) },
                        onDismiss = ::dismiss,
                        onOpenApp = {
                            startActivity(Intent(this@ClipboardShortcutActivity, MainActivity::class.java)
                                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                            dismiss()
                        },
                    )
                    if (feedback != null && feedback.timeoutMillis > 0L) {
                        delay(overlay.timeout(feedback.timeoutMillis,
                            feedback.presentation == ShortcutPresentation.FILE_ACTIONS))
                        if (session.state.value === state) finish()
                    }
                }
            }
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (::session.isInitialized) session.focusChanged(hasFocus)
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (!::session.isInitialized) return
        if (inFlight()) handoff(HandoffTrigger.WINDOW_LEAVING)
        else {
            graph.transferForegroundController.onUserLeavingForeground()
            if (session.state.value == ShortcutState.Opening) dismiss()
        }
    }

    override fun onStop() {
        super.onStop()
        // Locking the screen or covering the task need not produce a leave hint.
        if (::session.isInitialized && !isChangingConfigurations && !isFinishing && inFlight()) {
            handoff(HandoffTrigger.WINDOW_LEAVING)
        }
    }

    private fun inFlight() = when (session.state.value) {
        is ShortcutState.Running, is ShortcutState.Transferring -> true
        else -> false
    }

    private fun dismiss() {
        session.cancel()
        finish()
    }

    private fun toast(message: Int) = Toast.makeText(this, message, Toast.LENGTH_SHORT).show()

    private fun handoff(trigger: HandoffTrigger) {
        when (session.handoff(trigger)) {
            HandoffResult.KEEP_OPEN -> return toast(R.string.share_background_handoff_failed)
            HandoffResult.NOT_RUNNING -> return
            HandoffResult.UNPROTECTED -> warnBackgroundUnavailable()
            HandoffResult.PROTECTED -> if (trigger == HandoffTrigger.USER_REQUEST) toast(R.string.shortcut_background)
        }
        finish()
    }
}

private fun Context.warnBackgroundUnavailable() =
    Toast.makeText(this, R.string.shortcut_background_unavailable, Toast.LENGTH_SHORT).show()

private class ShortcutViewModel(
    graph: AppGraph,
    launch: ShortcutLaunch?,
    private val onUnprotected: () -> Unit,
) : ViewModel() {
    val session = launch?.let {
        ShortcutSession(
            scope = graph.shortcutScope,
            launch = launch,
            devices = graph.deviceStoreState,
            reload = { graph.retryDeviceLoad().join() },
            execute = { direction, request ->
                when (direction) {
                    TransferDirection.DOWNLOAD -> graph.deviceOperations.copyFromDevice(request)
                    TransferDirection.UPLOAD -> graph.deviceOperations.pushCurrentClipboard(request.deviceId)
                }
            },
            registerRequest = { device, job, opId ->
                graph.registerClipboardRequest(device, launch.shortcut.direction, job, opId)
            },
            promote = { graph.transferForegroundController.promoteForBackgroundHandoff(it, "shortcut_handoff") },
            reportBackground = graph::reportClipboardCompletion,
            diagnostics = graph.diagnostics,
        )
    }

    override fun onCleared() {
        if (session?.releaseWindow() == HandoffResult.UNPROTECTED) onUnprotected()
    }
}
