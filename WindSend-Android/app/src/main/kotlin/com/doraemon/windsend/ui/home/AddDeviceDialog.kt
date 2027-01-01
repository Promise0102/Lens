package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustActions
import com.doraemon.windsend.ui.rust.RustSurface
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustLabelAction
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.CanvasSegments
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import com.doraemon.windsend.ui.rust.RustDialog
import com.doraemon.windsend.ui.rust.RustButton
import com.doraemon.windsend.ui.rust.RustRing
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustField
import com.doraemon.windsend.ui.rust.RustSwitch
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.client.MatchOutcome
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile

/**
 * Three-mode device pairing dialog faithful to Flutter WindSend's `AddNewDeviceDialog`:
 * Automatic LAN Quick Pair, Direct IP:Port Quick Pair, and complete Manual configuration.
 */
private enum class PairRow {
    Notice, Search, Host, Port, Fetch, ManualHint, Name, Secret, Certificate, AutoSelect,
    Validation, Feedback, UpdateMatch, MatchedName,
}

@Composable
internal fun AddDeviceDialog(
    session: PairingSession,
    existingDevices: List<DeviceProfile>,
    nextDiagnosticOpId: () -> String,
    onDiscover: suspend () -> MatchOutcome,
    onPairAt: suspend (DeviceEndpoint) -> MatchOutcome,
    onCreateFromMatch: (
        outcome: MatchOutcome,
        autoSelect: Boolean,
        customName: String?,
        updateExistingDevice: DeviceProfile?,
    ) -> DeviceProfile,
    onSaveProfile: (DeviceProfile) -> Unit,
    onOpenDiagnostics: ((String) -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val resources = LocalResources.current
    var obscureSecret by remember { mutableStateOf(true) }
    var focusDirectHost by remember { mutableStateOf(false) }
    val directHostFocusRequester = remember { FocusRequester() }
    LaunchedEffect(focusDirectHost) {
        if (focusDirectHost) {
            directHostFocusRequester.requestFocus()
            focusDirectHost = false
        }
    }

    val mode = session.mode
    val attempt = session.attempt
    val isPairing = attempt is PairingAttempt.Running
    val readyOutcome = (attempt as? PairingAttempt.Ready)?.outcome
    val matchingExistingDevice = remember(readyOutcome, existingDevices) {
        val rawName = readyOutcome?.deviceName ?: return@remember null
        existingDevices.getOrNull(nameMatch(rawName, existingDevices, trimExisting = true))
    }
    val tree = RustUi.page(24, intArrayOf(
        mode.ordinal, isPairing.bit(), (readyOutcome != null).bit(), (matchingExistingDevice != null).bit(),
        session.updateExistingOnMatch.bit(), (session.validationError != null).bit(),
    ))
    val updateMatch = tree[1] != 0

    fun startDiscovery() {
        session.start(null, nextDiagnosticOpId(), existingDevices.map { it.name }, onDiscover)
    }

    fun startDirectPair() {
        val port = session.portText.trim().toIntOrNull() ?: 0
        endpointError(session.host, port)?.let {
            session.validationError = resources.getString(it)
            return
        }
        val endpoint = DeviceEndpoint.create(session.host, port)
        session.start(endpoint, nextDiagnosticOpId(), existingDevices.map { it.name }) { onPairAt(endpoint) }
    }

    fun submit() {
        if (tree[0] == 0) return
        if (tree[0] != 3) {
            val outcome = readyOutcome ?: return
            val existingTarget = matchingExistingDevice.takeIf { tree[0] == 2 }
            if (existingTarget != null) {
                session.validationError = null
                onSaveProfile(onCreateFromMatch(outcome, session.autoSelect, existingTarget.name, existingTarget))
                return
            }
            val cleanName = session.pairedDeviceName.trim()
            nameError(nameMatch(cleanName, existingDevices, trimExisting = true))?.let {
                session.validationError = resources.getString(it)
                return
            }
            session.validationError = null
            onSaveProfile(onCreateFromMatch(outcome, session.autoSelect, cleanName, null))
            return
        }
        validateManualDevice(
            resources = resources,
            existingDevices = existingDevices,
            editingId = null,
            name = session.deviceName,
            host = session.host,
            portText = session.portText,
            secretKey = session.secretKey,
            certPem = session.certPem,
            autoSelect = session.autoSelect,
        ).onSuccess { profile ->
            session.validationError = null
            onSaveProfile(profile)
        }.onFailure { err ->
            session.validationError = err.message
        }
    }

    RustDialog(
        onDismissRequest = onDismiss,
        title = { RustText(stringResource(R.string.add_device_title)) },
        text = {
            RustColumn(
                modifier = Modifier
                    .fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                PairingModeSelector(
                    selected = mode,
                    enabled = !isPairing,
                    onSelect = { next ->
                        focusDirectHost = session.selectMode(next)
                    },
                )

                for (row in tree.drop(2)) when (PairRow.entries[row]) {
                    PairRow.Notice -> QuickPairNoticeCard()
                    PairRow.Search -> RustActions(listOf(UiAction("filled",
                        stringResource(R.string.pairing_start_discovery), enabled = !isPairing, tap = ::startDiscovery)))
                    PairRow.Fetch -> RustActions(listOf(UiAction("filled",
                        stringResource(R.string.pairing_connect_fetch), enabled = !isPairing, tap = ::startDirectPair)))
                    PairRow.ManualHint -> RustText(
                        text = stringResource(R.string.pairing_manual_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    PairRow.Host -> RustField(
                        value = session.host,
                        onValueChange = session::changeHost,
                        enabled = !isPairing,
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Uri,
                            autoCorrectEnabled = false,
                        ),
                        label = { RustText(stringResource(R.string.pairing_field_host)) },
                        placeholder = { RustText(stringResource(R.string.pairing_field_host_hint)) },
                        modifier = Modifier
                            .fillMaxWidth()
                            .focusRequester(directHostFocusRequester),
                    )
                    PairRow.Port -> RustField(
                        value = session.portText,
                        onValueChange = session::changePort,
                        enabled = !isPairing,
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        label = { RustText(stringResource(R.string.pairing_field_port)) },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    PairRow.Name -> RustField(
                        value = session.deviceName,
                        onValueChange = { session.deviceName = it; session.validationError = null },
                        singleLine = true,
                        label = { RustText(stringResource(R.string.pairing_field_name)) },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    PairRow.Secret -> RustField(
                        value = session.secretKey,
                        onValueChange = { session.secretKey = it; session.validationError = null },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Password,
                            autoCorrectEnabled = false,
                        ),
                        label = { RustText(stringResource(R.string.pairing_field_secret)) },
                        visualTransformation = if (obscureSecret) {
                            PasswordVisualTransformation()
                        } else {
                            VisualTransformation.None
                        },
                        trailingIcon = {
                            RustIconButton(onClick = { obscureSecret = !obscureSecret }) {
                                RustIcon(
                                    glyph = if (obscureSecret) "visibility" else "visibility_off",
                                    contentDescription = stringResource(
                                        if (obscureSecret) {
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
                    PairRow.Certificate -> RustField(
                        value = session.certPem,
                        onValueChange = { session.certPem = it; session.validationError = null },
                        minLines = 3,
                        maxLines = 5,
                        label = { RustText(stringResource(R.string.pairing_field_cert)) },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    PairRow.MatchedName -> RustField(
                        value = session.pairedDeviceName,
                        onValueChange = {
                            session.pairedDeviceName = it
                            session.validationError = null
                        },
                        enabled = !isPairing,
                        singleLine = true,
                        label = { RustText(stringResource(R.string.pairing_field_name)) },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    PairRow.UpdateMatch -> RustRow(
                        modifier = Modifier
                            .fillMaxWidth()
                            .toggleable(
                                value = session.updateExistingOnMatch,
                                enabled = !isPairing,
                                role = Role.Switch,
                                onValueChange = { checked ->
                                    session.updateExistingOnMatch = checked
                                    session.validationError = null
                                },
                            )
                            .padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        RustColumn(modifier = Modifier.weight(1f)) {
                            RustText(
                                text = stringResource(
                                    R.string.pairing_update_existing_title,
                                    checkNotNull(matchingExistingDevice).name,
                                ),
                                style = MaterialTheme.typography.bodyMedium,
                            )
                            RustText(
                                text = stringResource(R.string.pairing_update_existing_subtitle),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        RustSwitch(
                            checked = session.updateExistingOnMatch,
                            enabled = !isPairing,
                            onCheckedChange = null,
                        )
                    }
                    PairRow.AutoSelect -> AutoSelectSwitchRow(
                        checked = session.autoSelect,
                        enabled = !isPairing,
                        onCheckedChange = { session.autoSelect = it },
                    )
                    PairRow.Validation -> session.validationError?.let { msg ->
                        StatusBanner(
                            containerColor = MaterialTheme.colorScheme.errorContainer,
                            contentColor = MaterialTheme.colorScheme.onErrorContainer,
                            text = msg,
                        )
                    }
                    PairRow.Feedback -> PairingFeedbackCard(attempt, onOpenDiagnostics)
                }
            }
        },
        dismissButton = {
            RustLabelAction(stringResource(R.string.common_cancel), onClick = onDismiss)
        },
        confirmButton = {
            RustButton(
                onClick = ::submit,
                enabled = tree[0] != 0,
            ) {
                val submitRes = if (updateMatch) {
                    R.string.add_device_update_submit
                } else {
                    R.string.add_device_submit
                }
                RustText(stringResource(submitRes))
            }
        },
    )
}

@Composable
private fun PairingModeSelector(
    selected: PairingMode,
    enabled: Boolean,
    onSelect: (PairingMode) -> Unit,
) {
    val modes = listOf(
        PairingMode.AUTO to R.string.pairing_mode_auto,
        PairingMode.DIRECT to R.string.pairing_mode_direct,
        PairingMode.MANUAL to R.string.pairing_mode_manual,
    )
    CanvasSegments(modes.map { (mode, label) -> mode to stringResource(label) },
        selected, enabled = enabled, onSelect = onSelect)
}

@Composable
private fun QuickPairNoticeCard() {
    RustSurface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        radius = 14.dp,
        modifier = Modifier.fillMaxWidth(),
    ) {
        RustColumn(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            RustText(
                text = stringResource(R.string.pairing_notice_title),
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
            RustText(
                text = stringResource(R.string.pairing_notice_hint),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
    }
}

@Composable
private fun PairingFeedbackCard(
    attempt: PairingAttempt,
    onOpenDiagnostics: ((String) -> Unit)? = null,
) {
    when (attempt) {
        PairingAttempt.Idle -> Unit

        is PairingAttempt.Running -> {
            RustSurface(
                color = MaterialTheme.colorScheme.surfaceContainerHighest,
                radius = 14.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                RustRow(
                    modifier = Modifier.padding(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    RustRing(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                    RustText(
                        text = attempt.targetAuthority?.let {
                            stringResource(R.string.pairing_connecting_to, it)
                        } ?: stringResource(R.string.pairing_scanning),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }

        is PairingAttempt.Ready -> {
            RustSurface(
                color = MaterialTheme.colorScheme.primaryContainer,
                radius = 14.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                RustColumn(
                    modifier = Modifier.padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    RustText(
                        text = attempt.outcome.deviceName,
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                    RustText(
                        text = attempt.outcome.endpoint.authority,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                    Spacer(modifier = Modifier.height(2.dp))
                    RustText(
                        text = stringResource(R.string.pairing_ready_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                }
            }
        }

        is PairingAttempt.Failed -> {
            val opId = attempt.diagnosticOpId
            StatusBanner(
                containerColor = MaterialTheme.colorScheme.errorContainer,
                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                text = mapDiscoveryFailureMessage(LocalResources.current, attempt.error),
                action = onOpenDiagnostics?.let { openDiagnostics ->
                    StatusBannerAction(
                        label = stringResource(R.string.feedback_action_diagnostics),
                        glyph = "bug_report",
                        onClick = { openDiagnostics(opId) },
                    )
                },
            )
        }
    }
}
