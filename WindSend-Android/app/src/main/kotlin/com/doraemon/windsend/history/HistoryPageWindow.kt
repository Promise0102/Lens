package com.doraemon.windsend.history

import com.doraemon.windsend.protocol.transfer.DownloadTargetBucket
import com.doraemon.windsend.runtime.RustRuntime
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.RandomAccess

/** Only file records occupy staging space. Bound both ordinary pages and a
 * deep reload containing many large JSON records. One record larger than
 * the batch target is processed alone, never truncated. Never stage inline text. */
internal class HistoryPageWindow {
    private val entries = ArrayList<TransferHistoryEntry>()
    private val slots = ArrayList<Int>()
    private val pending = ArrayList<ByteArray>()
    private var bytes = 0L
    val size get() = entries.size

    fun add(entry: TransferHistoryEntry, raw: String?) {
        if (!raw.isNullOrBlank()) {
            val data = raw.encodeToByteArray()
            if (bytes + data.size > BYTE_LIMIT || pending.size >= ROW_LIMIT) flush()
            bytes += data.size
            slots.add(entries.size)
            pending.add(data)
        }
        entries.add(entry)
    }

    private fun flush() {
        if (pending.isEmpty()) return
        val summaries = RustRuntime.historyDecode(pending.toTypedArray())
        check(summaries.size == slots.size)
        slots.forEachIndexed { i, index ->
            entries[index] = entries[index].copy(filesPayload = HistoryFilesCodec.unpack(summaries[i]))
        }
        bytes = 0
        slots.clear()
        pending.clear()
    }

    fun finish(hasMore: Boolean): HistoryPageResult {
        flush()
        return HistoryPageResult(entries, hasMore)
    }

    private companion object {
        const val ROW_LIMIT = 32
        const val BYTE_LIMIT = 1024 * 1024
    }
}

/** Immutable random access to the Rust packet in history.rs. A preview,
 * count, or image badge never decodes the rest of a batch. The bytes stay
 * local to this row and independent of the cursor and its database lifetime. */
internal class PackedHistoryItems(private val packet: ByteArray) : AbstractList<HistoryFileItem>(), RandomAccess {
    private val data = ByteBuffer.wrap(packet).order(ByteOrder.LITTLE_ENDIAN)
    val totalBytes = data.getLong(0)
    val fileCount = data.getInt(8)
    val directoryCount = data.getInt(12)
    override val size = data.getInt(16)
    val imagesOnly = data.getInt(20) != 0
    private val cache = arrayOfNulls<HistoryFileItem>(size)

    @Synchronized
    override fun get(index: Int): HistoryFileItem {
        cache[index]?.let { return it }
        var at = data.getInt(24 + 4 * index)
        val length = data.getLong(at)
        val directory = packet[at + 8].toInt() != 0
        at += 9
        fun text(): String? {
            val count = data.getInt(at)
            at += 4
            if (count == -1) return null
            val value = packet.decodeToString(at, at + count)
            at += count
            return value
        }
        val name = checkNotNull(text())
        val path = text() ?: name
        val mimeType = text()
        val uri = text()
        val origin = text()
        val bucket = DownloadTargetBucket.entries.find { it.name == origin }
        return HistoryFileItem(
            name = name, relativePath = path, sizeBytes = length, isDirectory = directory,
            mimeType = mimeType, locationUri = uri,
            origin = if (bucket == null) HistoryFileOrigin.Unspecified else HistoryFileOrigin.StandaloneDownload(bucket),
            uriAccess = HistoryUriAccess.fromWireValue(text()),
        ).also { cache[index] = it }
    }

    override fun equals(other: Any?): Boolean =
        this === other || (other is PackedHistoryItems && packet.contentEquals(other.packet)) || super.equals(other)

    override fun hashCode() = super.hashCode()
}
