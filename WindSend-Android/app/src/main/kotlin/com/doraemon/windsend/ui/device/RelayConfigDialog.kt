package com.doraemon.windsend.ui.device

import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.PanelRow
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.PromptNode
import com.doraemon.windsend.ui.rust.Fields
import com.doraemon.windsend.ui.rust.Field
import com.doraemon.windsend.ui.rust.FieldId
import com.doraemon.windsend.ui.rust.ProgressNode
import com.doraemon.windsend.ui.rust.bit
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalResources
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.platform.UserErrorMessageMapper
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.relay.RelayKdfCache
import com.doraemon.windsend.protocol.relay.RelayPingResult
import com.doraemon.windsend.ui.home.endpointError
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

private enum class RelayRow { Endpoint, PasswordOption, Password, Test, Result }

private enum class RelayTestStatus {
    IDLE,
    TESTING,
    SUCCESS,
    ERROR,
}

@Composable
fun RelayConfigDialog(
    device: DeviceProfile,
    nextDiagnosticOpId: () -> String,
    onTestRelay: suspend (host: String, port: Int, secretKey: String?, cachedKdf: RelayKdfCache?) -> RelayPingResult,
    onSave: (serverAddress: String, secretKey: String?, kdfCache: RelayKdfCache?) -> Unit,
    onOpenDiagnostics: ((String) -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val parsedInitial = remember(device.relayServerAddress) {
        DeviceEndpoint.parseAuthorityOrNull(device.relayServerAddress)
    }

    var host by remember(device.id) { mutableStateOf(parsedInitial?.host.orEmpty()) }
    var portText by remember(device.id) { mutableStateOf(parsedInitial?.port?.toString().orEmpty()) }
    var usePassword by remember(device.id) { mutableStateOf(device.relaySecretKey != null) }
    var password by remember(device.id) { mutableStateOf(device.relaySecretKey.orEmpty()) }
    var testStatus by remember { mutableStateOf(RelayTestStatus.IDLE) }
    var testMessage by remember { mutableStateOf<String?>(null) }
    var testFailedOpId by remember { mutableStateOf<String?>(null) }
    val testedKdfCache = remember(device.id) { mutableMapOf<Triple<String, Int, String?>, RelayKdfCache?>() }

    fun cacheKey(h: String, p: Int, secret: String?) = Triple(h, p, secret)

    fun resetTestFeedback() {
        if (testStatus != RelayTestStatus.IDLE) {
            testStatus = RelayTestStatus.IDLE
            testMessage = null
            testFailedOpId = null
        }
    }

    fun validateInputs(): Pair<DeviceEndpoint, String?>? {
        val port = portText.trim().toIntOrNull() ?: 0
        endpointError(host, port)?.let {
            testStatus = RelayTestStatus.ERROR
            testMessage = resources.getString(it)
            return null
        }
        val endpoint = DeviceEndpoint.create(host, port)
        val secret = if (usePassword) password else null
        return endpoint to secret
    }

    val failedOpId = testFailedOpId
    val rows = RustUi.page(23, intArrayOf(
        LocalWindowInfo.current.containerDpSize.width.value.toInt(), (LocalDensity.current.fontScale * 1000).toInt(),
        testStatus.ordinal, usePassword.bit(), (testMessage != null).bit(),
        (!failedOpId.isNullOrBlank() && onOpenDiagnostics != null).bit(),
    ))
    val stacked = rows[0] != 0
    val isTesting = rows[1] != 0

    fun runTest() {
        if (testStatus == RelayTestStatus.TESTING) return
        val (endpoint, secret) = validateInputs() ?: return
        val key = cacheKey(endpoint.host, endpoint.port, secret)
        val existingCache = testedKdfCache[key] ?: if (
            endpoint.authority == device.relayServerAddress &&
            secret == device.relaySecretKey
        ) {
            device.relayKdfCache
        } else {
            null
        }

        testStatus = RelayTestStatus.TESTING
        testMessage = resources.getString(R.string.device_settings_relay_testing)
        testFailedOpId = null
        val opId = nextDiagnosticOpId()
        scope.launch(DiagnosticOperationContext(opId)) {
            try {
                val result = onTestRelay(endpoint.host, endpoint.port, secret, existingCache)
                testedKdfCache[key] = result.kdfCache
                testStatus = RelayTestStatus.SUCCESS
                testMessage = resources.getString(R.string.device_settings_relay_test_ok)
            } catch (err: CancellationException) {
                throw err
            } catch (err: Throwable) {
                testStatus = RelayTestStatus.ERROR
                testFailedOpId = opId
                testMessage = UserErrorMessageMapper.formatThrowable(resources, err)
            }
        }
    }

    val controls = buildList<PromptNode> {
        for (id in rows.drop(3)) when (RelayRow.entries[id]) {
            RelayRow.Endpoint -> {
                val hostInput = Field(FieldId.Host, R.string.pairing_field_host, host, !isTesting) {
                    if (testStatus != RelayTestStatus.TESTING) {
                        host = it
                        resetTestFeedback()
                    }
                }
                val portInput = Field(FieldId.Port, R.string.pairing_field_port, portText, !isTesting) {
                    if (testStatus != RelayTestStatus.TESTING) {
                        portText = it.filter(Char::isDigit)
                        resetTestFeedback()
                    }
                }
                if (stacked) {
                    add(Fields(hostInput))
                    add(Fields(portInput))
                } else add(Fields(hostInput, portInput))
            }
            RelayRow.PasswordOption -> add(PanelRow("check",
                resources.getString(R.string.device_settings_relay_use_password), open = usePassword,
                actions = listOf(UiAction("main", enabled = !isTesting) {
                    if (testStatus != RelayTestStatus.TESTING) {
                        usePassword = !usePassword
                        if (!usePassword) password = ""
                        resetTestFeedback()
                    }
                })))
            RelayRow.Password -> add(Fields(Field(FieldId.Secret,
                R.string.device_settings_relay_password_label, password, !isTesting) {
                if (testStatus != RelayTestStatus.TESTING) {
                    password = it
                    resetTestFeedback()
                }
            }))
            RelayRow.Test -> {
                if (isTesting) add(ProgressNode)
                add(PanelRow("actions", "", actions = listOf(UiAction("outline",
                    resources.getString(R.string.device_settings_relay_test), !isTesting, tap = ::runTest))))
            }
            RelayRow.Result -> testMessage?.let { message ->
                val diagnostics = if (rows[2] != 0 && failedOpId != null && onOpenDiagnostics != null)
                    listOf(UiAction("trace", resources.getString(R.string.feedback_action_diagnostics)) {
                        if (testFailedOpId == failedOpId) onOpenDiagnostics(failedOpId)
                    }) else emptyList()
                add(PanelRow("summary", message, error = testStatus == RelayTestStatus.ERROR,
                    actions = diagnostics, owner = failedOpId))
            }
        }
    }
    val close = { if (testStatus != RelayTestStatus.TESTING) onDismiss() }
    ShowPrompt(Prompt(close, resources.getString(R.string.device_settings_relay_dialog_title),
        rows = controls, actions = listOf(
            UiAction("plain", resources.getString(R.string.common_cancel), !isTesting, tap = close),
            UiAction("filled", resources.getString(R.string.common_save), !isTesting) {
                if (testStatus == RelayTestStatus.TESTING) return@UiAction
                val (endpoint, secret) = validateInputs() ?: return@UiAction
                onSave(endpoint.authority, secret, testedKdfCache[cacheKey(endpoint.host, endpoint.port, secret)])
            },
        )))
}
