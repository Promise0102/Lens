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
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import java.io.IOException
import java.util.Collections
import java.util.Locale
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

/**
 * Multi-worker streaming file downloader aligned with `windSend-rs/src/route/copy.rs::download_handler`.
 *
 * Key design properties:
 * - Reuses [SessionPool] (leader-probe + mode-dependent fan-out) so small/medium files stay on warm
 *   pooled sessions while large files fan out across parallel `[start, end)` range workers.
 * - Streams directly into [PositionedByteSink] with bounded reusable buffers (`128 KiB` per worker),
 *   avoiding full-chunk JVM allocations and eliminating the 64 MiB frame cap.
 * - Automatically adapts to destination seekability: random-access sinks (`MediaStore` / local
 *   `FileChannel` / seekable SAF) receive parallel range writes; non-seekable sinks stream
 *   monotonically in a single chunk without temporary staging files.
 * - Commits sinks only after all chunks finish; any error or cancellation aborts open sinks so
 *   incomplete files or orphaned `MediaStore` pending rows are cleaned up immediately.
 */
class FileDownloader(
    private val diagnostics: DiagnosticRecorder,
    private val clock: DiagnosticClock = SystemDiagnosticClock,
    private val minPartBytes: Long = ChunkPlanner.MIN_DOWNLOAD_MULTIPART_BYTES,
    private val streamBufferBytes: Int = ChunkPlanner.STREAM_BUFFER_BYTES,
) {
    init {
        require(minPartBytes > 0L) { "minPartBytes must be > 0, got $minPartBytes" }
        require(streamBufferBytes > 0) { "streamBufferBytes must be > 0, got $streamBufferBytes" }
    }

    suspend fun download(
        plan: DownloadPlan,
        deviceId: String,
        connector: SessionConnector,
        destinationFactory: DownloadDestinationFactory,
        maxConcurrency: Int,
        connectionPreference: ConnectionPreference = ConnectionPreference.AUTO,
        maxRelayConnections: Int = SessionPool.DEFAULT_MAX_RELAY_CONNECTIONS,
        timeouts: ClientTimeouts = ClientTimeouts(),
        onFirstResponseAccepted: (ConnectionMode) -> Unit = {},
        onProgress: (TransferProgressSnapshot) -> Unit = {},
    ): DownloadResult {
        require(!plan.isEmpty) { "DownloadPlan must contain at least one file or directory" }
        val effectiveConcurrency = maxConcurrency.coerceAtLeast(1)
        val startNanos = clock.monotonicNanos()

        val trace = diagnostics.startOperation(
            stage = DiagnosticStage.TRANSFER,
            event = "transfer.download.start",
            opId = currentDiagnosticOpId(),
            deviceId = deviceId,
            fields = mapOf(
                "fileCount" to plan.totalFiles.toString(),
                "directoryCount" to plan.directories.size.toString(),
                "totalBytes" to plan.totalBytes.toString(),
                "concurrency" to effectiveConcurrency.toString(),
            ),
        )

        val transferredBytes = AtomicLong(0L)
        val completedFiles = AtomicInteger(0)
        val activeDownloads = AtomicInteger(0)
        val firstAcceptedNotified = AtomicBoolean(false)
        val throttler = ProgressThrottler()
        val savedItems = Collections.synchronizedList(mutableListOf<SavedDownloadItem>())

        fun markFirstResponseAccepted(mode: ConnectionMode) {
            if (firstAcceptedNotified.compareAndSet(false, true)) {
                onFirstResponseAccepted(mode)
                trace.milestone(
                    event = "transfer.download.first_chunk",
                    level = DiagnosticLevel.DEBUG,
                    fields = mapOf("connectionMode" to mode.wireTag),
                )
            }
        }

        fun recordSaved(item: SavedDownloadItem) {
            synchronized(savedItems) {
                if (savedItems.size < MAX_TRACKED_SAVED_ITEMS) {
                    savedItems.add(item)
                }
            }
        }

        fun emitProgress(currentFileName: String, force: Boolean = false) {
            val snapshot = throttler.recordAndMaybeEmit(
                nowNanos = clock.monotonicNanos(),
                transferredBytes = transferredBytes.get(),
                totalBytes = plan.totalBytes,
                completedFiles = completedFiles.get(),
                totalFiles = plan.totalFiles,
                currentFileName = currentFileName,
                activeConnections = activeDownloads.get().coerceAtLeast(1),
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
            var createdEmptyDirCount = 0
            var skippedEmptyDirCount = 0
            try {
                if (plan.files.isEmpty()) {
                    emitProgress(currentFileName = plan.directories.firstOrNull().orEmpty(), force = true)
                } else {
                    val sizes = LongArray(plan.files.size) { plan.files[it].sizeBytes }
                    emitProgress(currentFileName = plan.files.first().fileName, force = true)
                    runTransferWorkers(
                        sizes, effectiveConcurrency, minPartBytes, true, pool, connectionPreference,
                        streamBufferBytes, activeDownloads,
                    ) { index, _ ->
                        val entry = plan.files[index]
                        val target = openSinkChecked(destinationFactory, entry)
                        val sink = target.sink
                        TransferFile(
                            size = entry.sizeBytes,
                            seekable = { sink.supportsRandomAccess },
                            exchange = { opened, chunk, buffer ->
                                opened.session.downloadFilePart(
                                    remotePath = entry.remotePath,
                                    start = chunk.start,
                                    end = chunk.end,
                                    sink = sink,
                                    buffer = buffer,
                                    readTimeoutMs = timeouts.transferReadMs,
                                ) { written ->
                                    markFirstResponseAccepted(opened.mode)
                                    transferredBytes.addAndGet(written.toLong())
                                    emitProgress(entry.fileName)
                                }
                                markFirstResponseAccepted(opened.mode)
                            },
                            commit = {
                                try {
                                    sink.commit()
                                } catch (err: IOException) {
                                    val action = if (entry.sizeBytes == 0L) "creating empty file" else "finalizing"
                                    throw ProtocolException.IoSource(
                                        "Failed $action '${entry.fileName}': ${err.message ?: err::class.java.simpleName}",
                                        err,
                                    )
                                }
                            },
                            abort = sink::abort,
                            close = sink::close,
                            completed = {
                                recordSaved(target.descriptor)
                                completedFiles.incrementAndGet()
                                emitProgress(entry.fileName, force = true)
                            },
                        )
                    }
                }

                // Only truly empty directories need explicit creation; populated directories were
                // already materialized by their files (including via MediaStore RELATIVE_PATH).
                for (dirPath in plan.emptyDirectories) {
                    if (createDirectoryChecked(destinationFactory, dirPath)) {
                        createdEmptyDirCount++
                    } else {
                        skippedEmptyDirCount++
                    }
                }

                val createdDirCount = plan.populatedDirectories.size + createdEmptyDirCount
                val poolStats = pool.stats()
                val elapsedMs = TimeUnit.NANOSECONDS.toMillis(
                    (clock.monotonicNanos() - startNanos).coerceAtLeast(0L),
                )
                val avgBytesPerSec = RustProtocol.averageRate(plan.totalBytes, elapsedMs)
                val finalMode = poolStats.mode ?: ConnectionMode.DIRECT
                val result = DownloadResult(
                    fileCount = plan.totalFiles,
                    createdDirectoryCount = createdDirCount,
                    createdEmptyDirectoryCount = createdEmptyDirCount,
                    skippedEmptyDirectoryCount = skippedEmptyDirCount,
                    totalBytes = plan.totalBytes,
                    elapsedMs = elapsedMs,
                    averageBytesPerSecond = avgBytesPerSec,
                    peakConnections = poolStats.peakConnections,
                    reusedSessions = poolStats.reusedCount,
                    connectionMode = finalMode,
                    savedItems = synchronized(savedItems) { savedItems.toList() },
                )

                trace.complete(
                    event = "transfer.download.complete",
                    fields = mapOf(
                        "fileCount" to result.fileCount.toString(),
                        "createdDirectoryCount" to result.createdDirectoryCount.toString(),
                        "createdEmptyDirectoryCount" to result.createdEmptyDirectoryCount.toString(),
                        "skippedEmptyDirectoryCount" to result.skippedEmptyDirectoryCount.toString(),
                        "totalBytes" to result.totalBytes.toString(),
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
                    event = "transfer.download.cancelled",
                    fields = mapOf(
                        "transferredBytes" to transferredBytes.get().toString(),
                        "totalBytes" to plan.totalBytes.toString(),
                    ),
                )
                throw err
            } catch (err: Throwable) {
                val errorKind = (err as? ProtocolException)?.errorKind ?: DiagnosticErrorKind.UNKNOWN
                trace.fail(
                    errorKind = errorKind,
                    event = "transfer.download.failed",
                    throwable = err,
                    fields = mapOf(
                        "transferredBytes" to transferredBytes.get().toString(),
                        "totalBytes" to plan.totalBytes.toString(),
                    ),
                )
                throw err
            } finally {
                withContext(NonCancellable) {
                    pool.close()
                }
            }
        }
    }

    private suspend fun createDirectoryChecked(
        destinationFactory: DownloadDestinationFactory,
        relativePath: String,
    ): Boolean {
        return try {
            destinationFactory.createDirectory(relativePath)
        } catch (err: ProtocolException) {
            throw err
        } catch (err: IOException) {
            throw ProtocolException.IoSource(
                "Unable to create directory '$relativePath': ${err.message ?: err::class.java.simpleName}",
                err,
            )
        } catch (err: SecurityException) {
            throw ProtocolException.StoragePermission("Write permission denied for directory '$relativePath'", err)
        }
    }

    private suspend fun openSinkChecked(
        destinationFactory: DownloadDestinationFactory,
        entry: DownloadFileEntry,
    ): OpenedDownloadTarget {
        return try {
            destinationFactory.openFileSink(entry)
        } catch (err: ProtocolException) {
            throw err
        } catch (err: IOException) {
            throw ProtocolException.IoSource(
                "Unable to create '${entry.fileName}': ${err.message ?: err::class.java.simpleName}",
                err,
            )
        } catch (err: SecurityException) {
            throw ProtocolException.StoragePermission("Write permission denied for '${entry.fileName}'", err)
        }
    }

    private fun formatMbps(bytesPerSecond: Long): String {
        val mbps = (bytesPerSecond.toDouble() * 8.0) / 1_000_000.0
        return String.format(Locale.US, "%.2f", mbps)
    }

    companion object {
        // Matches HistoryFilesCodec.MAX_STORED_ITEMS so medium-large folder downloads preserve
        // persistent URIs for every item recorded in history without unbounded memory growth.
        const val MAX_TRACKED_SAVED_ITEMS: Int = 200
    }
}
