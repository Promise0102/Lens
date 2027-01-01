package com.doraemon.windsend.transfer

import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.data.awaitSettled
import com.doraemon.windsend.diagnostics.DiagnosticErrorKind
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.putFailureDetails
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.TransferHistoryRecorder
import com.doraemon.windsend.io.FolderScanException
import com.doraemon.windsend.io.ResolvedUploadBatch
import com.doraemon.windsend.platform.classifyErrorKind
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.client.TransportRouter
import com.doraemon.windsend.protocol.device.DeviceActionExecutor
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.transfer.DownloadDestinationFactory
import com.doraemon.windsend.protocol.transfer.DownloadPlan
import com.doraemon.windsend.protocol.transfer.FileDownloader
import com.doraemon.windsend.protocol.transfer.FileUploader
import com.doraemon.windsend.protocol.transfer.SessionConnector
import com.doraemon.windsend.runtime.RustRuntime
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.launch

/**
 * Application-scoped coordinator owning active upload and download lifecycles independently of
 * Compose Activity / navigation scopes.
 *
 * Design rationale:
 * - Both uploads and downloads survive screen rotation and navigation between Home, Settings, and
 *   Diagnostics without dropping sockets or losing progress.
 * - `HomeScreen`, `DeviceCard`, `ShareReceiverActivity`, and `TransferForegroundService` observe
 *   the exact same [activeTransfers] and [completionEvents] streams with unified cancellation and
 *   per-device concurrency guards.
 */
class TransferCoordinator(
    private val scope: CoroutineScope,
    private val actionExecutor: DeviceActionExecutor,
    private val uploader: FileUploader,
    private val downloader: FileDownloader,
    private val destinationFactoryProvider: () -> DownloadDestinationFactory,
    private val devices: StateFlow<DeviceStoreState>,
    private val localDeviceNameProvider: () -> String,
    private val connectorFactory: (DeviceProfile, String, Boolean) -> SessionConnector,
    private val downloadClipboard: DownloadClipboard,
    private val awaitEnvironmentReady: suspend (DeviceProfile) -> Unit = {},
    private val registry: ActiveTransferRegistry = ActiveTransferRegistry(),
    private val onTransferLifecycleChanged: () -> Unit = {},
    private val diagnostics: DiagnosticRecorder = DiagnosticRecorder(),
    private val onCompletionEvent: (TransferCompletionEvent) -> Unit = {},
    private val historyRecorder: TransferHistoryRecorder = TransferHistoryRecorder.NoOp,
) {
    val activeTransfers = registry.activeTransfers

    private val _completionEvents = MutableSharedFlow<TransferCompletionEvent>(extraBufferCapacity = 16)
    val completionEvents: SharedFlow<TransferCompletionEvent> = _completionEvents.asSharedFlow()

    // This lock protects only primitive metadata, never I/O, membership or callbacks.
    private class Lifecycle {
        private val state = LongArray(1)
        private fun step(event: Int, a: Long = 0L, b: Long = 0L) = synchronized(state) {
            RustRuntime.transfer(state, event, a, b)
        }

        fun inspect(store: DeviceStoreState, profile: DeviceProfile?): Int {
            val status = when (store) {
                DeviceStoreState.Loading -> 0L
                DeviceStoreState.Failed -> -1L
                is DeviceStoreState.Ready -> 1L
            }
            return step(0, status, if (profile == null) 0L else 1L)
        }

        fun prepare(empty: Boolean, total: Long) =
            step(1, if (empty) -1L else total.coerceAtLeast(0L), TransportRouter.LARGE_TRANSFER_DIRECT_FIRST_BYTES)

        fun accepted() { step(2) }
        fun canRestart() = step(3) == 1
        fun finish() = step(4) == 1
        fun live() = step(5) == 1
    }

    fun startUpload(
        deviceId: String,
        resolveBatch: suspend () -> ResolvedUploadBatch,
        startKind: TransferStartKind = TransferStartKind.FILE_UPLOAD,
        operation: DiagnosticOperationContext? = null,
        sourceUriStrings: List<String> = emptyList(),
    ): TransferHandle = startOwnedUpload(
        deviceId, resolveBatch, startKind, operation, sourceUriStrings,
    ).releaseToApplication()

    internal fun startOwnedUpload(
        deviceId: String,
        resolveBatch: suspend () -> ResolvedUploadBatch,
        startKind: TransferStartKind = TransferStartKind.FILE_UPLOAD,
        operation: DiagnosticOperationContext? = null,
        sourceUriStrings: List<String> = emptyList(),
    ): OwnedTransfer {
        return launchDeviceTransfer(
            deviceId = deviceId,
            direction = TransferDirection.UPLOAD,
            startKind = startKind,
            initialTotalBytes = 0L,
            initialTotalFiles = 0,
            operation = operation,
            readGrants = ReadGrantCandidates.fromSources(sourceUriStrings),
        ) { transferId, diagnosticOpId, profile, lifecycle ->
            executeUpload(
                lifecycle = lifecycle,
                transferId = transferId,
                diagnosticOpId = diagnosticOpId,
                deviceId = profile.id,
                deviceName = profile.name,
                resolveBatch = resolveBatch,
            )
        }
    }

    fun startDownload(
        deviceId: String,
        plan: DownloadPlan,
        requestedAtMillis: Long = System.currentTimeMillis(),
        operation: DiagnosticOperationContext? = null,
    ): TransferHandle = startOwnedDownload(deviceId, plan, requestedAtMillis, operation).releaseToApplication()

    internal fun startOwnedDownload(
        deviceId: String,
        plan: DownloadPlan,
        requestedAtMillis: Long = System.currentTimeMillis(),
        operation: DiagnosticOperationContext? = null,
    ): OwnedTransfer {
        return launchDeviceTransfer(
            deviceId = deviceId,
            direction = TransferDirection.DOWNLOAD,
            startKind = TransferStartKind.DOWNLOAD,
            initialTotalBytes = plan.totalBytes,
            initialTotalFiles = plan.totalFiles,
            operation = operation,
        ) { transferId, diagnosticOpId, profile, lifecycle ->
            executeDownload(
                lifecycle = lifecycle,
                requestedAtMillis = requestedAtMillis,
                transferId = transferId,
                diagnosticOpId = diagnosticOpId,
                deviceId = profile.id,
                deviceName = profile.name,
                plan = plan,
            )
        }
    }

    private fun resolveProfile(deviceId: String): DeviceProfile? =
        (devices.value as? DeviceStoreState.Ready)?.findById(deviceId)

    private fun launchDeviceTransfer(
        deviceId: String,
        direction: TransferDirection,
        startKind: TransferStartKind,
        initialTotalBytes: Long,
        initialTotalFiles: Int,
        operation: DiagnosticOperationContext?,
        readGrants: ReadGrantCandidates = ReadGrantCandidates.None,
        runTransfer: suspend (
            transferId: TransferId, diagnosticOpId: String, profile: DeviceProfile, lifecycle: Lifecycle,
        ) -> TransferOutcome,
    ): OwnedTransfer {
        val initialDevices = devices.value
        val initialProfile = (initialDevices as? DeviceStoreState.Ready)?.findById(deviceId)
        // A UUID is a routing key, never a display name while the picker result awaits storage.
        val display = RustRuntime.transferPlan(5, direction.ordinal, if (initialProfile == null) 0 else 1, 0, 0)
        val initialName = initialProfile?.name.takeIf { display[2] != 0 }
        val transferId = TransferId(UUID.randomUUID().toString())
        val context = operation ?: DiagnosticOperationContext(diagnostics.nextOperationId())
        val diagnosticOpId = context.opId
        val outcomeDeferred = CompletableDeferred<TransferOutcome>()

        fun rejection(code: Int): TransferOutcome.Failed {
            val reason = RustRuntime.transferPlan(0, direction.ordinal, code, 0, 0)
            val error = DiagnosticErrorKind.entries[reason[1]]
            diagnostics.record(
                level = DiagnosticLevel.WARN,
                stage = DiagnosticStage.TRANSFER,
                event = events[reason[2]],
                opId = diagnosticOpId,
                deviceId = deviceId,
                errorKind = error,
                fields = mapOf("direction" to direction.name),
            )
            return TransferOutcome.Failed(
                deviceId = deviceId,
                deviceName = initialName,
                direction = direction,
                failureKind = TransferFailureKind.entries[reason[0]],
                errorKind = error,
                diagnosticOpId = diagnosticOpId,
            )
        }

        fun handle(cancel: () -> Unit): OwnedTransfer {
            val observer = TransferHandle(transferId, cancel, outcomeDeferred)
            return OwnedTransfer(observer) {
                // Rejections must be reported in submission order even if the transfer
                // scope has already stopped. Waiting for a live job never blocks the caller.
                outcomeDeferred.invokeOnCompletion {
                    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
                    val outcome = outcomeDeferred.getCompleted()
                    dispatchCompletionEvent(TransferCompletionEvent(transferId, outcome))
                }
            }
        }

        fun reject(reason: Int): OwnedTransfer {
            outcomeDeferred.complete(rejection(reason))
            return handle {}
        }

        val lifecycle = Lifecycle()
        val admission = lifecycle.inspect(initialDevices, initialProfile)
        if (admission < 0) return reject(admission)

        val initialState = ActiveTransferState(
            transferId = transferId,
            deviceId = deviceId,
            deviceName = initialName,
            direction = direction,
            phase = TransferPhase.entries[display[0]],
            startKind = startKind,
            totalBytes = if (display[1] == 0) 0L else initialTotalBytes,
            totalFiles = if (display[1] == 0) 0 else initialTotalFiles,
        )

        fun finalizeTransfer(outcome: TransferOutcome) {
            if (!lifecycle.finish()) return
            registry.release(deviceId, transferId)
            diagnostics.record(
                level = DiagnosticLevel.INFO,
                stage = DiagnosticStage.TRANSFER,
                event = when (outcome) {
                    is TransferOutcome.Cancelled -> "transfer.cancelled"
                    is TransferOutcome.Success -> "transfer.complete"
                    is TransferOutcome.Failed -> "transfer.failed"
                },
                opId = diagnosticOpId,
                deviceId = deviceId,
                fields = buildMap {
                    put("direction", direction.name)
                    put("transferId", transferId.value)
                    if (outcome is TransferOutcome.Failed) put("failure", outcome.failureKind.name)
                },
            )
            notifyLifecycleChanged(transferId, diagnosticOpId)
            outcomeDeferred.complete(outcome)
        }

        // Publish grant candidates with the claim so an immediate handoff sees them even
        // while the upload is still waiting for the device store or file metadata.
        val job = registry.claim(initialState, readGrants) {
            scope.launch(
                context = context,
                start = CoroutineStart.LAZY,
            ) {
                if (admission == 1) {
                    finalizeTransfer(runTransfer(transferId, diagnosticOpId, checkNotNull(initialProfile), lifecycle))
                    return@launch
                }
                if (devices.value == DeviceStoreState.Loading) {
                    diagnostics.record(
                        level = DiagnosticLevel.INFO,
                        stage = DiagnosticStage.TRANSFER,
                        event = "transfer.awaiting_devices",
                        opId = diagnosticOpId,
                        deviceId = deviceId,
                    )
                }
                val snapshot = devices.awaitSettled()
                ensureActive()
                val profile = (snapshot as? DeviceStoreState.Ready)?.findById(deviceId)
                val ready = lifecycle.inspect(snapshot, profile)
                val outcome = if (ready < 0) {
                    rejection(ready)
                } else {
                    checkNotNull(profile)
                    registry.updateState(deviceId, transferId) { it.copy(deviceName = profile.name) }
                    runTransfer(transferId, diagnosticOpId, profile, lifecycle)
                }
                finalizeTransfer(outcome)
            }
        } ?: return reject(BUSY)
        // Safety net for CoroutineStart.LAZY: if the job or parent scope is cancelled before
        // start() executes the body, invokeOnCompletion still runs and releases the per-device lock.
        job.invokeOnCompletion {
            finalizeTransfer(
                TransferOutcome.Cancelled(
                    deviceId = deviceId,
                    deviceName = initialName,
                    direction = direction,
                    diagnosticOpId = diagnosticOpId,
                ),
            )
        }
        if (lifecycle.live()) {
            notifyLifecycleChanged(transferId, diagnosticOpId)
        }
        job.start()

        return handle { registry.cancelTransfer(transferId) }
    }

    private fun publishPlan(
        transferId: TransferId,
        diagnosticOpId: String,
        deviceId: String,
        deviceName: String,
        direction: TransferDirection,
        route: Int,
        totalBytes: Long,
        totalFiles: Int,
        file: String?,
        directory: String?,
    ): TransferOutcome.Failed? {
        val plan = RustRuntime.transferPlan(
            1, direction.ordinal, route, if (file == null) 0 else 1, if (directory == null) 0 else 1,
        )
        if (plan[0] >= 0) {
            diagnostics.record(
                level = DiagnosticLevel.WARN,
                stage = DiagnosticStage.TRANSFER,
                event = events[plan[2]],
                opId = diagnosticOpId,
                deviceId = deviceId,
            )
            return TransferOutcome.Failed(
                deviceId = deviceId,
                deviceName = deviceName,
                direction = direction,
                failureKind = TransferFailureKind.entries[plan[0]],
                errorKind = DiagnosticErrorKind.entries[plan[1]],
                diagnosticOpId = diagnosticOpId,
            )
        }
        registry.updateState(deviceId, transferId) {
            it.copy(
                phase = TransferPhase.TRANSFERRING,
                totalBytes = totalBytes,
                totalFiles = totalFiles,
                currentFileName = when (plan[1]) {
                    1 -> file.orEmpty()
                    2 -> directory.orEmpty()
                    else -> ""
                },
            )
        }
        if (plan[2] != 0) notifyLifecycleChanged(transferId, diagnosticOpId)
        return null
    }

    private suspend fun executeUpload(
        lifecycle: Lifecycle,
        transferId: TransferId,
        diagnosticOpId: String,
        deviceId: String,
        deviceName: String,
        resolveBatch: suspend () -> ResolvedUploadBatch,
    ): TransferOutcome {
        var enteredActionExecutor = false
        return try {
            resolveBatch().use { batch ->
                val route = lifecycle.prepare(batch.plan.isEmpty, batch.plan.totalBytes)
                publishPlan(
                    transferId, diagnosticOpId, deviceId, deviceName, TransferDirection.UPLOAD, route,
                    batch.plan.totalBytes, batch.plan.totalFiles,
                    batch.plan.files.firstOrNull()?.displayName, batch.plan.emptyDirs.firstOrNull(),
                )?.let { return it }

                resolveProfile(deviceId)?.let { awaitEnvironmentReady(it) }
                val localName = localDeviceNameProvider()
                val preferDirectFirst = route == 2
                enteredActionExecutor = true
                val result = actionExecutor.execute(
                    deviceId = deviceId,
                    actionName = "pasteFile",
                    localDeviceName = localName,
                    // Skip LAN rediscovery if the peer already accepted uploadInfo on this IP;
                    // mid-stream socket drops mean the link broke, not that the host changed IP.
                    canRestart = lifecycle::canRestart,
                ) { currentProfile ->
                    uploader.upload(
                        plan = batch.plan,
                        deviceId = currentProfile.id,
                        connector = connectorFactory(currentProfile, localName, preferDirectFirst),
                        maxConcurrency = currentProfile.uploadThreads.coerceAtLeast(1),
                        onOperationAccepted = { mode ->
                            lifecycle.accepted()
                            registry.updateState(deviceId, transferId) { state ->
                                state.copy(connectionMode = mode)
                            }
                        },
                        onProgress = { snap ->
                            registry.updateState(deviceId, transferId) { state ->
                                state.copy(
                                    phase = TransferPhase.TRANSFERRING,
                                    transferredBytes = snap.transferredBytes,
                                    totalBytes = snap.totalBytes,
                                    completedFiles = snap.completedFiles,
                                    totalFiles = snap.totalFiles,
                                    currentFileName = snap.currentFileName,
                                    bytesPerSecond = snap.bytesPerSecond,
                                )
                            }
                        },
                    )
                }
                val mappedHistory = TransferHistoryMapper.fromUploadBatch(batch)
                historyRecorder.recordFileTransferAsync(
                    direction = HistoryDirection.OUTGOING,
                    peerDeviceId = deviceId,
                    peerDeviceName = deviceName,
                    items = mappedHistory.items,
                    totalBytes = result.totalBytes,
                    totalFileCount = mappedHistory.totalFileCount,
                    totalDirectoryCount = mappedHistory.totalDirectoryCount,
                    diagnosticOpId = diagnosticOpId,
                )
                TransferOutcome.Success(
                    deviceId = deviceId,
                    deviceName = deviceName,
                    direction = TransferDirection.UPLOAD,
                    completed = CompletedTransfer.Uploaded(result),
                    diagnosticOpId = diagnosticOpId,
                )
            }
        } catch (_: CancellationException) {
            TransferOutcome.Cancelled(
                deviceId = deviceId,
                deviceName = deviceName,
                direction = TransferDirection.UPLOAD,
                diagnosticOpId = diagnosticOpId,
            )
        } catch (err: Throwable) {
            buildFailedOutcome(
                deviceId = deviceId,
                deviceName = deviceName,
                direction = TransferDirection.UPLOAD,
                diagnosticOpId = diagnosticOpId,
                err = err,
                logPreExecutorFailure = !enteredActionExecutor,
            )
        }
    }

    private suspend fun executeDownload(
        lifecycle: Lifecycle,
        requestedAtMillis: Long,
        transferId: TransferId,
        diagnosticOpId: String,
        deviceId: String,
        deviceName: String,
        plan: DownloadPlan,
    ): TransferOutcome {
        var enteredActionExecutor = false
        return try {
            val route = lifecycle.prepare(plan.isEmpty, plan.totalBytes)
            publishPlan(
                transferId, diagnosticOpId, deviceId, deviceName, TransferDirection.DOWNLOAD, route,
                plan.totalBytes, plan.totalFiles,
                plan.files.firstOrNull()?.fileName, plan.directories.firstOrNull(),
            )?.let { return it }

            resolveProfile(deviceId)?.let { awaitEnvironmentReady(it) }
            val localName = localDeviceNameProvider()
            val preferDirectFirst = route == 2
            enteredActionExecutor = true
            val result = actionExecutor.execute(
                deviceId = deviceId,
                actionName = "download",
                localDeviceName = localName,
                canRestart = lifecycle::canRestart,
            ) { currentProfile ->
                downloader.download(
                    plan = plan,
                    deviceId = currentProfile.id,
                    connector = connectorFactory(currentProfile, localName, preferDirectFirst),
                    destinationFactory = destinationFactoryProvider(),
                    maxConcurrency = currentProfile.downloadThreads.coerceAtLeast(1),
                    onFirstResponseAccepted = { mode ->
                        lifecycle.accepted()
                        registry.updateState(deviceId, transferId) { state ->
                            state.copy(connectionMode = mode)
                        }
                    },
                    onProgress = { snap ->
                        registry.updateState(deviceId, transferId) { state ->
                            state.copy(
                                phase = TransferPhase.TRANSFERRING,
                                transferredBytes = snap.transferredBytes,
                                totalBytes = snap.totalBytes,
                                completedFiles = snap.completedFiles,
                                totalFiles = snap.totalFiles,
                                currentFileName = snap.currentFileName,
                                bytesPerSecond = snap.bytesPerSecond,
                            )
                        }
                    },
                )
            }

            val mappedDownloadHistory = TransferHistoryMapper.fromDownloadResult(plan, result)
            val record = historyRecorder.recordFileTransferAsync(
                direction = HistoryDirection.INCOMING,
                peerDeviceId = deviceId,
                peerDeviceName = deviceName,
                items = mappedDownloadHistory.items,
                totalBytes = result.totalBytes,
                totalFileCount = mappedDownloadHistory.totalFileCount,
                totalDirectoryCount = mappedDownloadHistory.totalDirectoryCount,
                diagnosticOpId = diagnosticOpId,
            )

            TransferOutcome.Success(
                deviceId = deviceId,
                deviceName = deviceName,
                direction = TransferDirection.DOWNLOAD,
                completed = CompletedTransfer.Downloaded(
                    result = result,
                    history = record,
                    clipboard = downloadClipboard.publishIfStandalone(
                        plan, result, requestedAtMillis, diagnostics, diagnosticOpId, deviceId,
                    ),
                ),
                diagnosticOpId = diagnosticOpId,
            )
        } catch (_: CancellationException) {
            TransferOutcome.Cancelled(
                deviceId = deviceId,
                deviceName = deviceName,
                direction = TransferDirection.DOWNLOAD,
                diagnosticOpId = diagnosticOpId,
            )
        } catch (err: Throwable) {
            buildFailedOutcome(
                deviceId = deviceId,
                deviceName = deviceName,
                direction = TransferDirection.DOWNLOAD,
                diagnosticOpId = diagnosticOpId,
                err = err,
                logPreExecutorFailure = !enteredActionExecutor,
            )
        }
    }

    private fun buildFailedOutcome(
        deviceId: String,
        deviceName: String,
        direction: TransferDirection,
        diagnosticOpId: String,
        err: Throwable,
        logPreExecutorFailure: Boolean,
    ): TransferOutcome.Failed {
        val errorKind = classifyErrorKind(err)
        val rejected = err as? ProtocolException.RequestRejected
        val plan = RustRuntime.transferPlan(
            if (rejected != null) 6 else 2, direction.ordinal,
            (err as? FolderScanException)?.reason?.ordinal ?: -1,
            (err as? ProtocolException.UploadLength)?.failure?.reason?.ordinal ?: -1,
            rejected?.statusCode ?: 0,
        )
        if (logPreExecutorFailure) {
            diagnostics.record(
                level = DiagnosticLevel.ERROR,
                stage = DiagnosticStage.TRANSFER,
                event = events[plan[2]],
                opId = diagnosticOpId,
                deviceId = deviceId,
                errorKind = errorKind,
                fields = buildMap {
                    putFailureDetails(err)
                    if (err is FolderScanException) {
                        put("scanReason", err.reason.name)
                        put("directoryIndex", err.directoryIndex.toString())
                        put("rowsRead", err.rowsRead.toString())
                    }
                },
            )
        }
        return TransferOutcome.Failed(
            deviceId = deviceId,
            deviceName = deviceName,
            direction = direction,
            failureKind = TransferFailureKind.entries[plan[0]],
            errorKind = errorKind,
            diagnosticOpId = diagnosticOpId,
            detailMessage = err.message ?: err::class.java.simpleName,
            serverStatusCode = rejected?.statusCode.takeIf { plan[1] != 0 },
        )
    }

    private fun dispatchCompletionEvent(event: TransferCompletionEvent) {
        onCompletionEvent(event)
        _completionEvents.tryEmit(event)
    }

    private fun notifyLifecycleChanged(transferId: TransferId, diagnosticOpId: String) {
        // A service failure must not prevent an accepted job from starting or delivering its result.
        runCatching(onTransferLifecycleChanged).onFailure { error ->
            diagnostics.record(
                level = DiagnosticLevel.WARN,
                stage = DiagnosticStage.TRANSFER,
                event = "transfer.lifecycle_notification_failed",
                opId = diagnosticOpId,
                fields = buildMap {
                    put("transferId", transferId.value)
                    putFailureDetails(error)
                },
            )
        }
    }

    private companion object {
        const val BUSY = -3
        val events = arrayOf(
            "transfer.rejected.device_not_found", "transfer.rejected.device_load_failed",
            "transfer.rejected.device_busy", "transfer.upload.empty_batch", "transfer.download.empty_plan",
            "transfer.upload.prepare_failed", "transfer.download.prepare_failed",
        )
    }
}
