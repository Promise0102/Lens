package com.doraemon.windsend.protocol.transfer

import com.doraemon.windsend.protocol.RustProtocol

data class ChunkRange(
    val start: Long,
    val end: Long,
) {
    init {
        require(start >= 0L) { "Chunk start must be non-negative, got $start" }
        require(end >= start) { "Chunk end ($end) must be >= start ($start)" }
    }

    val length: Long get() = end - start
}

/**
 * Splits a file into contiguous, non-overlapping `[start, end)` byte ranges matching `windSend-rs`
 * completeness checks (`verify_file_completeness` in `windSend-rs/src/file.rs`).
 */
object ChunkPlanner {
    // 10 MiB minimum upload chunk threshold matches Flutter WindSend so small/medium files never
    // waste parallel handshakes while large videos saturate LAN Wi-Fi across workers.
    const val MIN_MULTIPART_BYTES: Long = 10L * 1024L * 1024L

    // 4 MiB minimum download chunk threshold allows medium-to-large files (8+ MiB) to fan out
    // across pooled connections while keeping small files on a single warm TLS session.
    const val MIN_DOWNLOAD_MULTIPART_BYTES: Long = 4L * 1024L * 1024L

    // 128 KiB per-worker reusable buffer caps 10 workers at 1.25 MiB total heap (vs 200 MiB in
    // Flutter) while keeping TLS writes large enough for high throughput and instant cancellation.
    const val STREAM_BUFFER_BYTES: Int = 128 * 1024

    fun plan(
        fileSize: Long,
        supportsRandomAccess: Boolean,
        maxConcurrency: Int,
        minPartBytes: Long = MIN_MULTIPART_BYTES,
    ): List<ChunkRange> {
        require(fileSize >= 0L) { "fileSize must be non-negative, got $fileSize" }
        require(maxConcurrency > 0) { "maxConcurrency must be > 0, got $maxConcurrency" }
        require(minPartBytes > 0L) { "minPartBytes must be > 0, got $minPartBytes" }

        val ends = RustProtocol.chunks(fileSize, supportsRandomAccess, maxConcurrency, minPartBytes)
        return List(ends.size) { i -> ChunkRange(if (i == 0) 0 else ends[i - 1], ends[i]) }
    }
}

/**
 * Throttles UI progress updates and computes smoothed rolling throughput so high-speed LAN uploads
 * do not flood Compose recompositions with thousands of callbacks per second.
 */
class ProgressThrottler(
    private val minIntervalMs: Long = DEFAULT_MIN_INTERVAL_MS,
    private val speedWindowMs: Long = DEFAULT_SPEED_WINDOW_MS,
) {
    // Header and timestamp/byte pairs. Grow only when Rust cannot append in place.
    private var samples = LongArray(HEADER + 128 * 2)

    @Synchronized
    fun recordAndMaybeEmit(
        nowNanos: Long,
        transferredBytes: Long,
        totalBytes: Long,
        completedFiles: Int,
        totalFiles: Int,
        currentFileName: String,
        activeConnections: Int,
        force: Boolean = false,
    ): TransferProgressSnapshot? {
        while (true) {
            val speedBps = RustProtocol.progress(samples, nowNanos, transferredBytes, force, minIntervalMs, speedWindowMs)
            if (speedBps == -2L) {
                val size = samples.size
                val wrapped = 2 * samples[0].toInt()
                // Unwrap into the new half. The old head index and length remain valid.
                val larger = samples.copyOf(size + size - HEADER)
                samples.copyInto(larger, size, HEADER, HEADER + wrapped)
                samples = larger
                continue
            }
            if (speedBps < 0) return null
            return TransferProgressSnapshot(
                transferredBytes = transferredBytes,
                totalBytes = totalBytes,
                completedFiles = completedFiles,
                totalFiles = totalFiles,
                currentFileName = currentFileName,
                bytesPerSecond = speedBps,
                activeConnections = activeConnections,
            )
        }
    }

    companion object {
        const val DEFAULT_MIN_INTERVAL_MS: Long = 100L
        const val DEFAULT_SPEED_WINDOW_MS: Long = 1_500L
        private const val HEADER = 5
    }
}
