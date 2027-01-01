package com.doraemon.windsend.ui.device

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustStackScope
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustLabelAction
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.KeyboardOptions
import com.doraemon.windsend.ui.rust.RustDialog
import com.doraemon.windsend.ui.rust.RustButton
import com.doraemon.windsend.ui.rust.RustCheck
import com.doraemon.windsend.ui.rust.RustRing
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustField
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.platform.UserErrorMessageMapper
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.relay.RelayKdfCache
import com.doraemon.windsend.protocol.relay.RelayPingResult
import com.doraemon.windsend.ui.home.endpointError
import com.doraemon.windsend.ui.home.StatusBanner
import com.doraemon.windsend.ui.home.StatusBannerAction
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
    var obscurePassword by remember { mutableStateOf(true) }
    var testStatus by remember { mutableStateOf(RelayTestStatus.IDLE) }
    var testMessage by remember { mutableStateOf<String?>(null) }
    var testFailedOpId by remember { mutableStateOf<String?>(null) }
    val testedKdfCache = remember(device.id) { mutableMapOf<String, RelayKdfCache?>() }

    fun cacheKey(h: String, p: Int, secret: String?): String = "$h|$p|${secret ?: "<none>"}"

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

    RustDialog(
        onDismissRequest = { if (!isTesting) onDismiss() },
        title = { RustText(stringResource(R.string.device_settings_relay_dialog_title)) },
        text = {
            RustColumn(
                modifier = Modifier
                    .fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                for (id in rows.drop(3)) when (RelayRow.entries[id]) {
                    RelayRow.Endpoint -> {
                        val endpoint: @Composable RustStackScope.() -> Unit = {
                            RustField(
                                value = host,
                                onValueChange = {
                                    host = it
                                    resetTestFeedback()
                                },
                                enabled = !isTesting,
                                singleLine = true,
                                keyboardOptions = KeyboardOptions(
                                    keyboardType = KeyboardType.Uri,
                                    autoCorrectEnabled = false,
                                ),
                                label = { RustText(stringResource(R.string.pairing_field_host)) },
                                modifier = if (stacked) Modifier.fillMaxWidth() else Modifier.weight(1f),
                            )
                            RustField(
                                value = portText,
                                onValueChange = {
                                    portText = it.filter(Char::isDigit)
                                    resetTestFeedback()
                                },
                                enabled = !isTesting,
                                singleLine = true,
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                                label = { RustText(stringResource(R.string.pairing_field_port)) },
                                modifier = if (stacked) Modifier.fillMaxWidth() else Modifier.width(96.dp),
                            )
                        }
                        if (stacked) RustColumn(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), content = endpoint)
                        else RustRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), content = endpoint)
                    }
                    RelayRow.PasswordOption -> RustRow(
                        modifier = Modifier.fillMaxWidth().toggleable(
                            value = usePassword, enabled = !isTesting, role = Role.Checkbox,
                        ) { checked ->
                            usePassword = checked
                            if (!checked) password = ""
                            resetTestFeedback()
                        },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RustCheck(checked = usePassword, enabled = !isTesting, onCheckedChange = null)
                        Spacer(modifier = Modifier.width(4.dp))
                        RustText(
                            text = stringResource(R.string.device_settings_relay_use_password),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }

                    RelayRow.Password -> {
                        RustField(
                            value = password,
                            onValueChange = {
                                password = it
                                resetTestFeedback()
                            },
                            enabled = !isTesting,
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(
                                keyboardType = KeyboardType.Password,
                                autoCorrectEnabled = false,
                            ),
                            label = { RustText(stringResource(R.string.device_settings_relay_password_label)) },
                            visualTransformation = if (obscurePassword) {
                                PasswordVisualTransformation()
                            } else {
                                VisualTransformation.None
                            },
                            trailingIcon = {
                                RustIconButton(onClick = { obscurePassword = !obscurePassword }) {
                                    RustIcon(
                                        glyph = if (obscurePassword) "visibility" else "visibility_off",
                                        contentDescription = stringResource(
                                            if (obscurePassword) {
                                                R.string.pairing_toggle_secret_show
                                            } else {
                                                R.string.pairing_toggle_secret_hide
                                            },
                                        ),
                                    )
                                }
                            },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }

                    RelayRow.Test -> RustTextButton(
                        enabled = !isTesting,
                        onClick = {
                            val (endpoint, secret) = validateInputs() ?: return@RustTextButton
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
                        },
                    ) {
                        if (isTesting) {
                            RustRing(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                        }
                        RustText(stringResource(R.string.device_settings_relay_test))
                    }

                    RelayRow.Result -> testMessage?.let { msg ->
                        val (bg, fg) = when (testStatus) {
                            RelayTestStatus.ERROR -> {
                                MaterialTheme.colorScheme.errorContainer to MaterialTheme.colorScheme.onErrorContainer
                            }

                            RelayTestStatus.SUCCESS -> {
                                MaterialTheme.colorScheme.primaryContainer to MaterialTheme.colorScheme.onPrimaryContainer
                            }

                            else -> {
                                MaterialTheme.colorScheme.surfaceVariant to MaterialTheme.colorScheme.onSurfaceVariant
                            }
                        }
                        StatusBanner(
                            containerColor = bg,
                            contentColor = fg,
                            text = msg,
                            action = if (rows[2] != 0 && failedOpId != null && onOpenDiagnostics != null) {
                                StatusBannerAction(
                                    label = stringResource(R.string.feedback_action_diagnostics),
                                    glyph = "bug_report",
                                    onClick = { onOpenDiagnostics(failedOpId) },
                                )
                            } else {
                                null
                            },
                        )
                    }
                }
            }
        },
        dismissButton = {
            RustLabelAction(stringResource(R.string.common_cancel), enabled = !isTesting, onClick = onDismiss)
        },
        confirmButton = {
            RustButton(
                enabled = !isTesting,
                onClick = {
                    val (endpoint, secret) = validateInputs() ?: return@RustButton
                    val cached = testedKdfCache[cacheKey(endpoint.host, endpoint.port, secret)]
                    onSave(endpoint.authority, secret, cached)
                },
            ) {
                RustText(stringResource(R.string.common_save))
            }
        },
    )
}
