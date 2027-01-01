package com.doraemon.windsend.ui.backup

import androidx.annotation.StringRes
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.doraemon.windsend.R
import com.doraemon.windsend.backup.BackupArchive
import com.doraemon.windsend.backup.BackupContents
import com.doraemon.windsend.backup.BackupService
import com.doraemon.windsend.backup.BackupTooLarge
import com.doraemon.windsend.backup.InvalidBackup
import com.doraemon.windsend.backup.RestorePlan
import com.doraemon.windsend.backup.RestoreResult
import com.doraemon.windsend.backup.RestoreSelection
import com.doraemon.windsend.backup.UnlockFailed
import com.doraemon.windsend.backup.UnsupportedBackup
import com.doraemon.windsend.data.DevicesChanged
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.runtime.RustRuntime
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException
import java.util.UUID

// The wire indices match workflow::backup_failure. Exception objects, operation IDs,
// localized strings, document buffers and passphrases stay on Android.
private enum class BackupOperation(val label: String, @param:StringRes val progress: Int) {
    PREPARE("export.prepare", R.string.backup_preparing),
    WRITE("export.write", R.string.backup_writing),
    READ("restore.read", R.string.backup_reading),
    UNLOCK("restore.unlock", R.string.backup_reading),
    RESTORE("restore.commit", R.string.backup_restoring),
}

private enum class BackupFailure { OTHER, TOO_LARGE, UNSUPPORTED, READ, UNLOCK, CHANGED }

private fun Exception.backupFailure() = when (this) {
    is BackupTooLarge -> BackupFailure.TOO_LARGE
    is UnsupportedBackup -> BackupFailure.UNSUPPORTED
    is IOException, is SecurityException -> BackupFailure.READ
    is UnlockFailed -> BackupFailure.UNLOCK
    is DevicesChanged -> BackupFailure.CHANGED
    else -> BackupFailure.OTHER
}

private val failureMessages = intArrayOf(
    R.string.backup_export_too_large, R.string.backup_prepare_error, R.string.backup_write_error,
    R.string.backup_version_error, R.string.backup_too_large, R.string.backup_read_error,
    R.string.backup_invalid, R.string.backup_unlock_error, R.string.backup_changed, R.string.backup_restore_error,
)

internal data class BackupError(
    @param:StringRes val messageRes: Int,
    val opId: String?,
)

// Active multi-step states own the correlation opId so returning to Start can never leak a stale
// ID into a subsequent picker launch or unrelated operation.
internal sealed interface BackupStep {
    data object Start : BackupStep
    class Save(val bytes: ByteArray, val opId: String) : BackupStep {
        // A random handle can survive rotation without persisting the document or its data.
        val pickerKey = UUID.randomUUID().toString()
    }
    class Unlock(val archive: BackupArchive.Locked, val opId: String) : BackupStep
    class Review(
        val contents: BackupContents,
        val encrypted: Boolean,
        val opId: String,
    ) : BackupStep {
        var selection by mutableStateOf(RestoreSelection(contents))
    }
}

internal enum class RestoreWarning {
    LOCALE_REFRESH_FAILED,
    PARTIAL_COMMIT,
}

internal sealed interface BackupNotice {
    data object Exported : BackupNotice
    class Restored(
        plan: RestorePlan,
        val warning: RestoreWarning? = null,
        val opId: String? = null,
    ) : BackupNotice {
        val added = plan.added
        val updated = plan.updated.size
        val skipped = plan.skipped
        private val banner = RustUi.page(46, intArrayOf(
            warning?.ordinal ?: -1, added, updated, skipped, (plan.settings != null).bit(),
        ))
        val headline = when (banner[0]) {
            1 -> R.string.backup_refresh_error
            2 -> R.string.backup_partial_commit_error
            else -> R.string.backup_restored
        }
        val showCounts = banner[1] != 0
        val settingsRestored = banner[2] != 0
        val isWarning = banner[3] != 0
    }
}

private data class StepTransition(
    val step: BackupStep,
    val notice: BackupNotice? = null,
)

// Retained across Activity recreation, never serialized to the system's saved state bundle.
internal class BackupSession(
    private val service: BackupService,
    private val diagnostics: DiagnosticRecorder,
    mainDispatcher: CoroutineDispatcher = Dispatchers.Main.immediate,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val cryptoDispatcher: CoroutineDispatcher = Dispatchers.Default,
) {
    private val scope = CoroutineScope(SupervisorJob() + mainDispatcher)
    // Only picker metadata survives here. The buffer belongs to the Save step.
    private val picker = longArrayOf(1, 0, 0)
    private enum class Event {
        AWAITING, BUSY, LAUNCH, VISIBILITY, CANCEL, RESULT, COMPLETED, WRITE_FAILED, PICKER_FAILED, RESET, CLOSE, START,
        OTHER_RESULT,
    }
    private enum class Command { IGNORE, ALLOW, DISCARD, LATE, INTERRUPTED, WRITE, UNOWNED }

    private fun transition(event: Event, flag: Boolean = false) = Command.entries[
        RustRuntime.backupTransition(picker, event.ordinal, scope.isActive, progress != null, step is BackupStep.Save, flag)
    ]

    var step by mutableStateOf<BackupStep>(BackupStep.Start)
        private set
    var notice by mutableStateOf<BackupNotice?>(null)
        private set
    var progress by mutableStateOf<Int?>(null)
        private set
    var error by mutableStateOf<BackupError?>(null)
        private set

    // Keep draft form state in retained memory so picker cancellation, write failures, wrong
    // passwords, or screen rotation never force the user to re-enter toggles and passphrases.
    private var explicitIncludeDevices by mutableStateOf<Boolean?>(null)
    var includeSettings by mutableStateOf(true)
        private set
    var encrypt by mutableStateOf(true)
        private set
    var exportPassword by mutableStateOf("")
        private set
    var exportConfirmation by mutableStateOf("")
        private set
    var unlockPassword by mutableStateOf("")
        private set

    fun isIncludeDevicesSelected(hasExportableDevices: Boolean): Boolean =
        RustUi.page(44, intArrayOf(hasExportableDevices.bit(), explicitIncludeDevices?.bit() ?: -1))[0] != 0

    fun updateIncludeDevices(checked: Boolean) {
        if (!scope.isActive) return
        explicitIncludeDevices = checked
        notice = null
    }

    fun updateIncludeSettings(checked: Boolean) {
        if (!scope.isActive) return
        includeSettings = checked
        notice = null
    }

    fun updateEncrypt(enabled: Boolean) {
        if (!scope.isActive) return
        encrypt = enabled
        exportPassword = ""
        exportConfirmation = ""
        notice = null
    }

    fun updateExportPassword(value: String) {
        if (!scope.isActive) return
        exportPassword = value
        notice = null
    }

    fun updateExportConfirmation(value: String) {
        if (!scope.isActive) return
        exportConfirmation = value
        notice = null
    }

    fun updateUnlockPassword(value: String) {
        if (!scope.isActive) return
        unlockPassword = value
    }

    // Reattaching to an open system picker after rotation must not create a second document.
    fun consumeSavePickerLaunch(saveStep: BackupStep.Save): Boolean =
        transition(Event.LAUNCH, step === saveStep) == Command.ALLOW

    val isWorking: Boolean
        get() = progress != null

    val isAwaitingSavePicker: Boolean
        get() = transition(Event.AWAITING) == Command.ALLOW

    private val isBusy: Boolean
        get() = transition(Event.BUSY) == Command.ALLOW

    fun setRouteForeground(foreground: Boolean) {
        if (transition(Event.VISIBILITY, foreground) == Command.DISCARD) {
            discardPendingSave(step as BackupStep.Save, SAVE_CANCEL_REASON_ROUTE_COVERED)
        }
    }

    fun cancelSave() {
        if (transition(Event.CANCEL) == Command.DISCARD) {
            discardPendingSave(step as BackupStep.Save, SAVE_CANCEL_REASON_USER)
        }
    }

    fun prepare(hasExportableDevices: Boolean) {
        if (!scope.isActive || isBusy) return
        val devices = isIncludeDevicesSelected(hasExportableDevices)
        val settings = includeSettings
        val password = if (encrypt) exportPassword.toCharArray() else null
        val opId = diagnostics.nextOperationId()
        runStep(
            operation = BackupOperation.PREPARE,
            opId = opId,
            workDispatcher = ioDispatcher,
            fields = mapOf("devices" to "$devices", "settings" to "$settings", "encrypted" to "${password != null}"),
        ) {
            try {
                StepTransition(BackupStep.Save(service.prepare(devices, settings, password), opId))
            } finally {
                password?.fill('\u0000')
            }
        }
    }

    fun save(uri: String?, pickerKey: String? = null) {
        val owner = (step as? BackupStep.Save)?.pickerKey
        val event = if (pickerKey == null || pickerKey == owner) Event.RESULT else Event.OTHER_RESULT
        when (val command = transition(event, uri != null)) {
            Command.DISCARD -> return discardPendingSave(step as BackupStep.Save, SAVE_CANCEL_REASON_PICKER)
            Command.LATE -> {
                checkNotNull(uri)
                record("export.write.late_result_discarded", opId = null)
                scope.launch(ioDispatcher) { service.deleteDocumentBestEffort(uri) }
                return
            }
            Command.INTERRUPTED, Command.UNOWNED -> {
                // A keyed result after process death cannot establish exclusive ownership.
                checkNotNull(uri)
                val opId = diagnostics.nextOperationId()
                notice = null
                record("export.write.interrupted", opId = opId)
                if (command == Command.INTERRUPTED) {
                    scope.launch(ioDispatcher) { service.deleteDocumentBestEffort(uri) }
                }
                error = BackupError(R.string.backup_export_interrupted, opId)
                return
            }
            Command.WRITE -> Unit
            else -> return
        }
        checkNotNull(uri)
        val pending = step as BackupStep.Save
        runStep(
            operation = BackupOperation.WRITE,
            opId = pending.opId,
            workDispatcher = ioDispatcher,
        ) {
            try {
                service.write(uri, pending.bytes)
                StepTransition(BackupStep.Start, notice = BackupNotice.Exported)
            } catch (failure: Throwable) {
                service.deleteDocumentBestEffort(uri)
                throw failure
            } finally {
                pending.bytes.fill(0)
            }
        }
    }

    fun open(uri: String?) {
        if (!scope.isActive || uri == null || isBusy) return
        val opId = diagnostics.nextOperationId()
        unlockPassword = ""
        runStep(
            operation = BackupOperation.READ,
            opId = opId,
            workDispatcher = ioDispatcher,
        ) {
            val next = when (val archive = service.read(uri)) {
                is BackupArchive.Locked -> BackupStep.Unlock(archive, opId)
                is BackupArchive.Plain -> BackupStep.Review(archive.contents, encrypted = false, opId)
            }
            StepTransition(next)
        }
    }

    fun unlock() {
        if (transition(Event.START) != Command.ALLOW) return
        val locked = step as? BackupStep.Unlock ?: return
        val password = unlockPassword.toCharArray()
        runStep(
            operation = BackupOperation.UNLOCK,
            opId = locked.opId,
            workDispatcher = cryptoDispatcher,
        ) {
            try {
                StepTransition(BackupStep.Review(locked.archive.unlock(password), encrypted = true, locked.opId))
            } finally {
                password.fill('\u0000')
            }
        }
    }

    fun confirm(plan: RestorePlan) {
        if (transition(Event.START) != Command.ALLOW) return
        val opId = (step as? BackupStep.Review)?.opId ?: diagnostics.nextOperationId()
        runStep(
            operation = BackupOperation.RESTORE,
            opId = opId,
            workDispatcher = ioDispatcher,
            fields = mapOf(
                "added" to plan.added.toString(),
                "updated" to plan.updated.size.toString(),
                "skipped" to plan.skipped.toString(),
                "settings" to (plan.settings != null).toString(),
            ),
        ) {
            val restoredNotice = when (val result = service.restore(plan)) {
                RestoreResult.Applied -> BackupNotice.Restored(plan)
                is RestoreResult.RefreshFailed -> {
                    record(
                        "restore.refresh.failed",
                        opId = opId,
                        fields = mapOf("target" to "locale"),
                        failure = result.localeRefreshError,
                    )
                    BackupNotice.Restored(
                        plan = plan,
                        warning = RestoreWarning.LOCALE_REFRESH_FAILED,
                        opId = opId,
                    )
                }

                is RestoreResult.PartialCommit -> {
                    record("restore.partial_commit", opId = opId, failure = result.cause)
                    BackupNotice.Restored(
                        plan = plan,
                        warning = RestoreWarning.PARTIAL_COMMIT,
                        opId = opId,
                    )
                }
            }
            StepTransition(BackupStep.Start, notice = restoredNotice)
        }
    }

    private fun runStep(
        operation: BackupOperation,
        opId: String,
        workDispatcher: CoroutineDispatcher,
        fields: Map<String, String> = emptyMap(),
        action: suspend () -> StepTransition,
    ) {
        // Outgoing route animations keep a retired session attached briefly; never mutate
        // state or emit an orphaned *.started diagnostic event onto a cancelled scope.
        if (transition(Event.START) != Command.ALLOW) return
        val event = operation.label
        val owner = step
        progress = operation.progress
        notice = null
        error = null
        record("$event.started", opId = opId, fields = fields)
        scope.launch {
            try {
                val completed = withContext(workDispatcher) { action() }
                val pendingSave = completed.step as? BackupStep.Save
                if (transition(Event.COMPLETED, pendingSave != null) == Command.DISCARD) {
                    record("$event.completed", opId = opId)
                    // Another route covered Backup while preparation was running; scrub the buffer
                    // immediately so returning never springs an unexpected system save picker.
                    discardPendingSave(checkNotNull(pendingSave), SAVE_CANCEL_REASON_ROUTE_COVERED)
                    return@launch
                }
                step = completed.step
                notice = completed.notice
                if (completed.notice == BackupNotice.Exported) {
                    exportPassword = ""
                    exportConfirmation = ""
                } else if (completed.step is BackupStep.Review) {
                    unlockPassword = ""
                }
                record("$event.completed", opId = opId)
            } catch (cancelled: CancellationException) {
                record("$event.cancelled", opId = opId)
                throw cancelled
            } catch (failure: Exception) {
                record("$event.failed", opId = opId, failure = failure)
                val plan = RustUi.page(45, intArrayOf(
                    operation.ordinal, failure.backupFailure().ordinal, (step === owner).bit(),
                ))
                when (plan[1]) {
                    1 -> if (transition(Event.WRITE_FAILED, step === owner) == Command.DISCARD) {
                        (owner as BackupStep.Save).bytes.fill(0)
                        step = BackupStep.Start
                    }
                    2 -> {
                        unlockPassword = ""
                        step = BackupStep.Start
                    }
                }
                error = BackupError(failureMessages[plan[0]], opId)
            } finally {
                progress = null
            }
        }
    }

    fun pickerFallback(fallbackAction: String, failure: Throwable?) {
        if (!scope.isActive) return
        diagnostics.record(
            level = DiagnosticLevel.WARN,
            stage = DiagnosticStage.STORAGE,
            event = "backup.picker.fallback",
            opId = (step as? BackupStep.Save)?.opId,
            fields = mapOf(
                "fallbackAction" to fallbackAction,
                "errorType" to (failure?.javaClass?.simpleName ?: "unknown"),
            ),
        )
    }

    fun pickerFailed(failure: Throwable) {
        val action = transition(Event.PICKER_FAILED)
        if (action == Command.IGNORE) return
        val pendingSave = step as? BackupStep.Save
        val opId = pendingSave?.opId ?: diagnostics.nextOperationId()
        record("picker.failed", opId = opId, failure = failure)
        if (action == Command.DISCARD) {
            checkNotNull(pendingSave).bytes.fill(0)
            step = BackupStep.Start
        }
        notice = null
        error = BackupError(R.string.backup_picker_error, opId)
    }

    fun dismissError() {
        if (!scope.isActive) return
        error = null
    }

    fun reset() {
        if (transition(Event.RESET) == Command.IGNORE) return
        (step as? BackupStep.Save)?.bytes?.fill(0)
        unlockPassword = ""
        step = BackupStep.Start
        notice = null
        error = null
    }

    fun close() {
        scope.cancel()
        (step as? BackupStep.Save)?.bytes?.fill(0)
        val action = transition(Event.CLOSE, step !is BackupStep.Start)
        exportPassword = ""
        exportConfirmation = ""
        unlockPassword = ""
        // Drop retained archive data on leave without clearing a non-secret completion banner
        // mid-way through the outgoing route transition.
        if (action == Command.DISCARD) {
            step = BackupStep.Start
            error = null
        }
    }

    private fun discardPendingSave(pending: BackupStep.Save, reason: String) {
        pending.bytes.fill(0)
        step = BackupStep.Start
        record("export.write.cancelled", opId = pending.opId, fields = mapOf("reason" to reason))
    }

    private fun record(
        event: String,
        opId: String?,
        fields: Map<String, String> = emptyMap(),
        failure: Throwable? = null,
    ) {
        // Parser and provider exception messages can contain credentials or private document paths.
        val eventFields = if (failure == null) {
            fields
        } else {
            buildMap {
                putAll(fields)
                put("errorType", failure.javaClass.simpleName)
                if (failure is InvalidBackup) put("reason", failure.reason)
            }
        }
        diagnostics.record(
            level = if (failure == null) DiagnosticLevel.INFO else DiagnosticLevel.ERROR,
            stage = DiagnosticStage.STORAGE,
            event = "backup.$event",
            opId = opId,
            fields = eventFields,
        )
    }

    private companion object {
        const val SAVE_CANCEL_REASON_USER = "user"
        const val SAVE_CANCEL_REASON_PICKER = "picker"
        const val SAVE_CANCEL_REASON_ROUTE_COVERED = "route_covered"
    }
}
