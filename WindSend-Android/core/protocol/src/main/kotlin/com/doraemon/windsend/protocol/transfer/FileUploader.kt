package com.doraemon.windsend.protocol.transfer

import com.doraemon.windsend.diagnostics.DiagnosticClock
import com.doraemon.windsend.diagnostics.DiagnosticErrorKind
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.SystemDiagnosticClock
import com.doraemon.windsend.diagnostics.currentDiagnosticOpId
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.client.ClientTimeouts
import com.doraemon.windsend.protocol.io.PositionedByteSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import java.io.IOException
import java.security.SecureRandom
import java.util.Locale
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

/**
 * Multi-worker zero-copy streaming file uploader aligned with `windSend-rs/src/route/paste.rs`.
 *
 * Key design properties:
 * - Sends `uploadInfo` first on a single pooled session, which naturally probes direct vs relay
 *   mode and warms connection #1 before chunk workers fan out.
 * - Opens file descriptors lazily and caps live workers + buffers strictly to [maxConcurrency],
 *   preventing Android FD exhaustion (`EMFILE`) and multi-hundred-megabyte JVM heap spikes.
 * - Shares a single seekable [PositionedByteSource] across parallel chunks of a large file via
 *   thread-safe positional reads (`FileChannel.read(buf, pos)`), closing it immediately when its
 *   last chunk finishes or on cancellation.
 */
class FileUploader(
    private val diagnostics: DiagnosticRecorder,
    private val clock: DiagnosticClock = SystemDiagnosticClock,
    private val idGenerator: () -> Long = ::nextNonZeroUnsigned32,
    private val minPartBytes: Long = ChunkPlanner.MIN_MULTIPART_BYTES,
    private val streamBufferBytes: Int = ChunkPlanner.STREAM_BUFFER_BYTES,
) {
    init {
        require(minPartBytes > 0L) { "minPartBytes must be > 0, got $minPartBytes" }
        require(streamBufferBytes > 0) { "streamBufferBytes must be > 0, got $streamBufferBytes" }
    }

    suspend fun upload(
        plan: UploadPlan,
        deviceId: String,
        connector: SessionConnector,
        maxConcurrency: Int,
        connectionPreference: ConnectionPreference = ConnectionPreference.AUTO,
        maxRelayConnections: Int = SessionPool.DEFAULT_MAX_RELAY_CONNECTIONS,
        timeouts: ClientTimeouts = ClientTimeouts(),
        onOperationAccepted: (ConnectionMode) -> Unit = {},
        onProgress: (TransferProgressSnapshot) -> Unit = {},
    ): UploadResult {
        require(!plan.isEmpty) { "UploadPlan must contain at least one file or empty directory" }
        val effectiveConcurrency = maxConcurrency.coerceAtLeast(1)
        val opId = idGenerator()
        val startNanos = clock.monotonicNanos()

        val trace = diagnostics.startOperation(
            stage = DiagnosticStage.TRANSFER,
            event = "transfer.upload.start",
            opId = currentDiagnosticOpId(),
            deviceId = deviceId,
            fields = mapOf(
                "protocolOpId" to opId.toString(),
                "fileCount" to plan.totalFiles.toString(),
                "emptyDirCount" to plan.emptyDirs.size.toString(),
                "totalBytes" to plan.totalBytes.toString(),
                "concurrency" to effectiveConcurrency.toString(),
                "zeroCopy" to (plan.spoolFallbackFileCount == 0).toString(),
                "zeroCopyFiles" to plan.zeroCopyFileCount.toString(),
                "spoolFallbackFiles" to plan.spoolFallbackFileCount.toString(),
            ),
        )

        val transferredBytes = AtomicLong(0L)
        val effectiveTotalBytes = AtomicLong(plan.totalBytes)
        val completedFiles = AtomicInteger(0)
        val activeUploads = AtomicInteger(0)
        val throttler = ProgressThrottler()

        fun emitProgress(currentFileName: String, force: Boolean = false) {
            val snapshot = throttler.recordAndMaybeEmit(
                nowNanos = clock.monotonicNanos(),
                transferredBytes = transferredBytes.get(),
                totalBytes = effectiveTotalBytes.get(),
                completedFiles = completedFiles.get(),
                totalFiles = plan.totalFiles,
                currentFileName = currentFileName,
                activeConnections = activeUploads.get().coerceAtLeast(1),
                force = force,
            )
            if (snapshot != null) {
                onProgress(snapshot)
            }
        }

        return withContext(DiagnosticOperationContext(trace.opId)) {
            val pool = SessionPool(
                scope = this,
                connector = connector,
                maxDirectConnections = effectiveConcurrency,
                maxRelayConnections = maxRelayConnections,
                relayEndTimeoutMs = timeouts.probeMs,
                trace = trace,
            )
            try {
                val opInfo = plan.toOperationInfo()
                val probeMode = pool.exchange(connectionPreference) { opened ->
                    opened.session.sendUploadOperationInfo(opId, opInfo, timeouts.readMs)
                    opened.mode
                }
                onOperationAccepted(probeMode)
                trace.milestone(
                    event = "transfer.upload.info_accepted",
                    level = DiagnosticLevel.DEBUG,
                    fields = mapOf("connectionMode" to probeMode.wireTag),
                )

                if (plan.files.isEmpty()) {
                    emitProgress(currentFileName = plan.emptyDirs.firstOrNull().orEmpty(), force = true)
                } else {
                    val usedFileIds = HashSet<Long>(plan.files.size * 2)
                    emitProgress(currentFileName = plan.files.first().displayName, force = true)

                    val sizes = LongArray(plan.files.size) { index ->
                        val entry = plan.files[index]
                        if (entry.readMode == UploadReadMode.SEQUENTIAL_STREAM) -1L else entry.sizeBytes
                    }
                    runTransferWorkers(
                        sizes, effectiveConcurrency, minPartBytes, false, pool, connectionPreference,
                        streamBufferBytes, activeUploads, nextId = { nextUniqueId(usedFileIds) },
                    ) { index, fileId ->
                        val entry = plan.files[index]
                        val (source, size) = openSourceForUpload(entry, effectiveTotalBytes)
                        TransferFile(
                            size = size,
                            seekable = { source.supportsRandomAccess },
                            exchange = { opened, chunk, buffer ->
                                opened.session.uploadFilePart(
                                    opId = opId,
                                    fileId = fileId,
                                    relativePath = entry.relativePath,
                                    fileSize = size,
                                    start = chunk.start,
                                    end = chunk.end,
                                    source = source,
                                    buffer = buffer,
                                    readTimeoutMs = timeouts.transferReadMs,
                                ) { delta ->
                                    transferredBytes.addAndGet(delta.toLong())
                                    emitProgress(entry.displayName)
                                }
                            },
                            close = source::close,
                            completed = {
                                completedFiles.incrementAndGet()
                                emitProgress(entry.displayName, force = true)
                            },
                        )
                    }
                }

                val poolStats = pool.stats()
                val elapsedMs = TimeUnit.NANOSECONDS.toMillis(
                    (clock.monotonicNanos() - startNanos).coerceAtLeast(0L),
                )
                val finalTotalBytes = effectiveTotalBytes.get()
                val avgBytesPerSec = RustProtocol.averageRate(finalTotalBytes, elapsedMs)
                val result = UploadResult(
                    opId = opId,
                    fileCount = plan.totalFiles,
                    emptyDirCount = plan.emptyDirs.size,
                    totalBytes = finalTotalBytes,
                    elapsedMs = elapsedMs,
                    averageBytesPerSecond = avgBytesPerSec,
                    peakConnections = poolStats.peakConnections,
                    reusedSessions = poolStats.reusedCount,
                    connectionMode = poolStats.mode ?: probeMode,
                    allZeroCopy = plan.spoolFallbackFileCount == 0,
                )

                trace.complete(
                    event = "transfer.upload.complete",
                    fields = mapOf(
                        "protocolOpId" to opId.toString(),
                        "fileCount" to result.fileCount.toString(),
                        "emptyDirCount" to result.emptyDirCount.toString(),
                        "totalBytes" to result.totalBytes.toString(),
                        "zeroCopy" to result.allZeroCopy.toString(),
                        "peakConnections" to result.peakConnections.toString(),
                        "reusedSessions" to result.reusedSessions.toString(),
                        "connectionMode" to result.connectionMode.wireTag,
                        "throughputMbps" to formatMbps(avgBytesPerSec),
                    ),
                )
                result
            } catch (err: CancellationException) {
                trace.fail(
                    errorKind = DiagnosticErrorKind.CANCELLED,
                    event = "transfer.upload.cancelled",
                    fields = mapOf(
                        "protocolOpId" to opId.toString(),
                        "transferredBytes" to transferredBytes.get().toString(),
                        "totalBytes" to effectiveTotalBytes.get().toString(),
                    ),
                )
                throw err
            } catch (err: Throwable) {
                val errorKind = (err as? ProtocolException)?.errorKind ?: DiagnosticErrorKind.UNKNOWN
                trace.fail(
                    errorKind = errorKind,
                    event = "transfer.upload.failed",
                    throwable = err,
                    fields = buildMap {
                        put("protocolOpId", opId.toString())
                        put("transferredBytes", transferredBytes.get().toString())
                        put("totalBytes", effectiveTotalBytes.get().toString())
                        if (err is ProtocolException.UploadLength) {
                            put("fileId", err.fileId.toString())
                            put("lengthFailure", err.failure.reason.name)
                            put("declaredBytes", err.failure.declaredBytes.toString())
                            put("failureOffset", err.failure.failureOffset.toString())
                        }
                    },
                )
                throw err
            } finally {
                withContext(NonCancellable) {
                    pool.close()
                }
            }
        }
    }

    private suspend fun openSourceForUpload(
        entry: UploadSourceEntry,
        effectiveTotalBytes: AtomicLong,
    ): OpenedUploadSource {
        val source = try {
            entry.openSource()
        } catch (err: ProtocolException) {
            throw err
        } catch (err: IOException) {
            throw ProtocolException.IoSource(
                "Unable to open '${entry.displayName}': ${err.message ?: err::class.java.simpleName}",
                err,
            )
        } catch (err: SecurityException) {
            throw ProtocolException.StoragePermission(
                "Read permission denied for '${entry.displayName}'",
                err,
            )
        }
        val actualSize = try {
            source.sizeBytes
        } catch (err: Throwable) {
            runCatching { source.close() }
            throw ProtocolException.IoSource("Unable to read size of '${entry.displayName}'", err)
        }
        if (actualSize < 0L) {
            runCatching { source.close() }
            throw ProtocolException.IoSource(
                "Source '${entry.displayName}' reported negative size ($actualSize)",
            )
        }
        try {
            if (actualSize != entry.sizeBytes) {
                // Adapt lazily to the live FileChannel size instead of aborting the batch when SAF
                // folders report stale COLUMN_SIZE metadata; desktop windSend-rs validates each file's
                // completeness strictly against that file's wire head.fileSize.
                effectiveTotalBytes.updateAndGet { RustProtocol.adjustedSize(it, entry.sizeBytes, actualSize) }
                diagnostics.record(
                    level = DiagnosticLevel.DEBUG,
                    stage = DiagnosticStage.TRANSFER,
                    event = "transfer.upload.source_size_adjusted",
                    opId = currentDiagnosticOpId(),
                    fields = mapOf(
                        "fileName" to entry.displayName,
                        "plannedBytes" to entry.sizeBytes.toString(),
                        "actualBytes" to actualSize.toString(),
                    ),
                )
            }
        } catch (err: Throwable) {
            runCatching { source.close() }
            throw err
        }
        return OpenedUploadSource(source = source, actualSize = actualSize)
    }

    private data class OpenedUploadSource(
        val source: PositionedByteSource,
        val actualSize: Long,
    )

    private fun nextUniqueId(used: MutableSet<Long>): Long {
        while (true) {
            val candidate = idGenerator()
            if (used.add(candidate)) return candidate
        }
    }

    private fun formatMbps(bytesPerSecond: Long): String {
        val mbps = (bytesPerSecond.toDouble() * 8.0) / 1_000_000.0
        return String.format(Locale.US, "%.2f", mbps)
    }

    companion object {
        private val random: SecureRandom by lazy { SecureRandom() }

        fun nextNonZeroUnsigned32(): Long {
            val unsigned = random.nextInt().toUInt().toLong()
            return if (unsigned == 0L) 1L else unsigned
        }
    }
}
