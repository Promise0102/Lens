package com.doraemon.windsend.ui.home

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.doraemon.windsend.data.DeviceNameResolver
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.protocol.client.MatchOutcome
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

internal enum class PairingMode { AUTO, DIRECT, MANUAL }

internal sealed interface PairingAttempt {
    data object Idle : PairingAttempt
    data class Running(val targetAuthority: String?) : PairingAttempt
    data class Ready(val outcome: MatchOutcome) : PairingAttempt
    data class Failed(val error: Throwable, val diagnosticOpId: String) : PairingAttempt
}

// Keep credentials and any in-flight match only in memory across Activity recreation.
// The dialog owns this lifetime, so closing it cancels the request and drops the draft.
internal class PairingSession(dispatcher: CoroutineDispatcher = Dispatchers.Main.immediate) {
    private val scope = CoroutineScope(dispatcher)

    var mode by mutableStateOf(PairingMode.AUTO)
        private set
    var attempt by mutableStateOf<PairingAttempt>(PairingAttempt.Idle)
        private set
    var deviceName by mutableStateOf("")
    var pairedDeviceName by mutableStateOf("")
    var updateExistingOnMatch by mutableStateOf(false)
    var host by mutableStateOf("")
        private set
    var portText by mutableStateOf(DeviceEndpoint.DEFAULT_PORT.toString())
        private set
    var secretKey by mutableStateOf("")
    var certPem by mutableStateOf("")
    var autoSelect by mutableStateOf(true)
    var validationError by mutableStateOf<String?>(null)

    private enum class Event { Select, Edit, Start, Ready, Failure, Cancel, Close }

    @Synchronized
    private fun transition(
        event: Event,
        next: PairingMode = mode,
        payload: PairingAttempt = PairingAttempt.Idle,
        names: List<String> = emptyList(),
    ): Int {
        val p = RustUi.page(51, intArrayOf(event.ordinal, mode.ordinal, next.ordinal,
            (attempt is PairingAttempt.Running).bit(), scope.isActive.bit()))
        when (p[0]) {
            0 -> return 0
            1 -> attempt = PairingAttempt.Idle
            2 -> {
                mode = next
                autoSelect = p[1] != 0
                attempt = PairingAttempt.Idle
            }
            3, 5 -> attempt = payload
            4 -> {
                val ready = payload as PairingAttempt.Ready
                pairedDeviceName = DeviceNameResolver.nextAvailableName(ready.outcome.deviceName, names)
                updateExistingOnMatch = false
                attempt = ready
            }
        }
        validationError = null
        return if (p[2] != 0) 2 else 1
    }

    fun selectMode(next: PairingMode) = transition(Event.Select, next) == 2

    fun changeHost(value: String) {
        if (transition(Event.Edit) != 0) host = value
    }

    fun changePort(value: String) {
        if (transition(Event.Edit) != 0) portText = value.filter(Char::isDigit)
    }

    fun start(
        endpoint: DeviceEndpoint?,
        opId: String,
        existingNames: List<String>,
        match: suspend () -> MatchOutcome,
    ) {
        if (transition(Event.Start, payload = PairingAttempt.Running(endpoint?.authority)) == 0) return
        scope.launch(DiagnosticOperationContext(opId)) {
            try {
                transition(Event.Ready, payload = PairingAttempt.Ready(match()), names = existingNames)
            } catch (err: CancellationException) {
                transition(Event.Cancel)
                throw err
            } catch (err: Throwable) {
                transition(Event.Failure, payload = PairingAttempt.Failed(err, opId))
            }
        }
    }

    fun close() {
        scope.cancel()
        transition(Event.Close)
    }
}
