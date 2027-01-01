package com.doraemon.windsend.protocol.transfer

import com.doraemon.windsend.protocol.RustProtocol
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedDeque
import java.util.concurrent.atomic.AtomicInteger

/** One descriptor per live file. Only the Rust-selected last owner can publish or close it. */
internal class TransferFile(
    val size: Long,
    val seekable: () -> Boolean,
    val exchange: suspend (OpenedSession, ChunkRange, ByteArray) -> Unit,
    val close: () -> Unit,
    val completed: () -> Unit,
    val commit: (() -> Unit)? = null,
    val abort: (() -> Unit)? = null,
) {
    val lease = longArrayOf(1, 0) // ranges outstanding, shared descriptor
}

// Ordinals match workers.rs. Only the producer touches the cursor. A worker owns
// one slot until its session, scratch buffer and final descriptor action are done.
private enum class Work { DONE, WAIT, OPEN, SINGLE, LOCAL, RANGE }
private enum class Finish { HOLD, CLOSE, COMMIT, ABORT, COMMIT_SHARED }

internal suspend fun runTransferWorkers(
    sizes: LongArray,
    concurrency: Int,
    minimum: Long,
    download: Boolean,
    pool: SessionPool,
    preference: ConnectionPreference,
    bufferSize: Int,
    active: AtomicInteger,
    nextId: () -> Long = { 0L },
    open: suspend (index: Int, fileId: Long) -> TransferFile,
) {
    val queue = RustProtocol.batch(sizes, concurrency, minimum, download)
    val cursor = LongArray(8)
    val returned = Channel<Unit>(concurrency)
    val buffers = ConcurrentLinkedDeque<ByteArray>()
    val live = ConcurrentHashMap.newKeySet<TransferFile>()

    fun finish(file: TransferFile, drain: Boolean) {
        val action = synchronized(file) {
            Finish.entries[RustProtocol.finishFile(file.lease, download, drain)]
        }
        if (action == Finish.HOLD) return
        live.remove(file)
        when (action) {
            Finish.CLOSE -> runCatching(file.close)
            Finish.ABORT -> runCatching(checkNotNull(file.abort)).onFailure { runCatching(file.close) }
            Finish.COMMIT, Finish.COMMIT_SHARED -> {
                try {
                    checkNotNull(file.commit).invoke()
                } catch (err: Throwable) {
                    val failed = runCatching(checkNotNull(file.abort)).exceptionOrNull()
                    // A normal abort owns the single-file descriptor. Shared sinks
                    // also require close after a failed commit, even if abort threw.
                    if (action == Finish.COMMIT_SHARED || failed != null) runCatching(file.close)
                    if (failed != null) err.addSuppressed(failed)
                    throw err
                }
                runCatching(file.close)
            }
            Finish.HOLD -> return
        }
        if (!drain) file.completed()
    }

    suspend fun runRange(file: TransferFile, range: ChunkRange) {
        pool.exchange(preference) { session ->
            val buffer = buffers.pollLast() ?: ByteArray(bufferSize)
            active.incrementAndGet()
            try {
                file.exchange(session, range, buffer)
            } finally {
                active.decrementAndGet()
                buffers.addLast(buffer)
            }
        }
    }

    try {
        coroutineScope {
            var shared: TransferFile? = null
            var opened: TransferFile? = null
            var released = false
            while (true) {
                ensureActive()
                val work = Work.entries[RustProtocol.work(
                    cursor, queue, concurrency, minimum, released, opened?.size ?: -1L, opened?.seekable?.invoke() ?: false,
                )]
                opened?.let {
                    it.lease[0] = cursor[3]
                    it.lease[1] = 1
                }
                opened = null
                released = false
                val index = cursor[2].toInt()
                when (work) {
                    Work.DONE -> break
                    Work.WAIT -> {
                        returned.receive()
                        released = true
                    }
                    Work.OPEN -> {
                        shared = open(index, nextId()).also { live.add(it) }
                        opened = shared
                    }
                    Work.SINGLE, Work.LOCAL, Work.RANGE -> {
                        // Capture all mutable cursor values before dispatch to another thread.
                        val file = if (work == Work.RANGE) checkNotNull(shared) else null
                        val fileId = if (file == null) nextId() else 0L
                        val range = if (file != null) ChunkRange(cursor[6], cursor[7]) else null
                        launch {
                            try {
                                val target = file ?: open(index, fileId).also { live.add(it) }
                                if (work != Work.LOCAL) runRange(target, range ?: ChunkRange(0, target.size))
                                ensureActive()
                                finish(target, drain = false)
                                check(returned.trySend(Unit).isSuccess)
                            } catch (err: CancellationException) {
                                // A provider may cancel only its child. The producer must not wait
                                // forever for an unreturned slot or continue to the local phase.
                                this@coroutineScope.cancel(err)
                                throw err
                            }
                        }
                    }
                }
            }
        }
    } finally {
        // All workers have joined, including children cancelled before first dispatch.
        for (file in live) finish(file, drain = true)
    }
}
