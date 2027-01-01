package com.doraemon.windsend.ui.home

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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalResources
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
        if (tree[0] == 0 || session.mode != mode || session.attempt !== attempt) return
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

    val controls = buildList<PromptNode> {
        val tabs = listOf(R.string.pairing_mode_auto, R.string.pairing_mode_direct, R.string.pairing_mode_manual)
        add(PanelRow("segments", "", selection = mode.ordinal, actions = tabs.mapIndexed { index, label ->
            UiAction(index.toString(), resources.getString(label), enabled = !isPairing) {
                session.selectMode(PairingMode.entries[index])
            }
        }))
        for (id in tree.drop(2)) when (PairRow.entries[id]) {
            PairRow.Notice -> add(PanelRow("summary", resources.getString(R.string.pairing_notice_title),
                resources.getString(R.string.pairing_notice_hint)))
            PairRow.Search -> add(PanelRow("actions", "", actions = listOf(UiAction("filled",
                resources.getString(R.string.pairing_start_discovery), !isPairing, tap = ::startDiscovery))))
            PairRow.Fetch -> add(PanelRow("actions", "", actions = listOf(UiAction("filled",
                resources.getString(R.string.pairing_connect_fetch), !isPairing, tap = ::startDirectPair))))
            PairRow.ManualHint -> add(PanelRow("summary", resources.getString(R.string.pairing_manual_hint)))
            PairRow.Host -> add(Fields(Field(FieldId.Host, R.string.pairing_field_host, session.host, !isPairing,
                hint = R.string.pairing_field_host_hint, focus = mode == PairingMode.DIRECT, edit = session::changeHost)))
            PairRow.Port -> add(Fields(Field(FieldId.Port, R.string.pairing_field_port,
                session.portText, !isPairing, edit = session::changePort)))
            PairRow.Name -> add(Fields(Field(FieldId.Name, R.string.pairing_field_name, session.deviceName) {
                session.deviceName = it
                session.validationError = null
            }))
            PairRow.Secret -> add(Fields(Field(FieldId.Secret, R.string.pairing_field_secret, session.secretKey) {
                session.secretKey = it
                session.validationError = null
            }))
            PairRow.Certificate -> add(Fields(Field(FieldId.Certificate, R.string.pairing_field_cert, session.certPem) {
                session.certPem = it
                session.validationError = null
            }))
            PairRow.MatchedName -> add(Fields(Field(FieldId.MatchedName, R.string.pairing_field_name,
                session.pairedDeviceName, !isPairing) {
                session.pairedDeviceName = it
                session.validationError = null
            }))
            PairRow.UpdateMatch -> add(PanelRow("toggle", resources.getString(R.string.pairing_update_existing_title,
                checkNotNull(matchingExistingDevice).name), resources.getString(R.string.pairing_update_existing_subtitle),
                open = session.updateExistingOnMatch, actions = listOf(UiAction("main", enabled = !isPairing) {
                    session.updateExistingOnMatch = !session.updateExistingOnMatch
                    session.validationError = null
                })))
            PairRow.AutoSelect -> add(PanelRow("toggle", resources.getString(R.string.pairing_auto_select_ip),
                open = session.autoSelect, actions = listOf(UiAction("main", enabled = !isPairing) {
                    session.autoSelect = !session.autoSelect
                })))
            PairRow.Validation -> session.validationError?.let { add(PanelRow("summary", it, error = true)) }
            PairRow.Feedback -> when (attempt) {
                PairingAttempt.Idle -> Unit
                is PairingAttempt.Running -> {
                    add(ProgressNode)
                    add(PanelRow("summary", attempt.targetAuthority?.let {
                        resources.getString(R.string.pairing_connecting_to, it)
                    } ?: resources.getString(R.string.pairing_scanning)))
                }
                is PairingAttempt.Ready -> add(PanelRow("summary", attempt.outcome.deviceName,
                    attempt.outcome.endpoint.authority, status = resources.getString(R.string.pairing_ready_hint)))
                is PairingAttempt.Failed -> add(PanelRow("summary",
                    mapDiscoveryFailureMessage(resources, attempt.error), error = true, owner = attempt,
                    actions = if (onOpenDiagnostics == null) emptyList() else listOf(
                        UiAction("trace", resources.getString(R.string.feedback_action_diagnostics)) {
                            if (session.attempt === attempt) onOpenDiagnostics(attempt.diagnosticOpId)
                        })))
            }
        }
    }
    val submitLabel = if (updateMatch) R.string.add_device_update_submit else R.string.add_device_submit
    ShowPrompt(Prompt(onDismiss, resources.getString(R.string.add_device_title), rows = controls, owner = session,
        actions = listOf(
            UiAction("plain", resources.getString(R.string.common_cancel), tap = onDismiss),
            UiAction("filled", resources.getString(submitLabel), enabled = tree[0] != 0, tap = ::submit),
        )))
}
