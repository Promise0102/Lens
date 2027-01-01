package com.doraemon.windsend.history

import com.doraemon.windsend.runtime.RustRuntime

/** The native codec reads and writes the existing SQLite v1 JSON format. */
object HistoryFilesCodec {
    const val MAX_STORED_ITEMS: Int = 200
    private const val STRIDE = 8

    fun buildPayload(
        items: List<HistoryFileItem>,
        totalBytes: Long,
        totalFileCount: Int = items.count { !it.isDirectory },
        totalDirectoryCount: Int = items.count { it.isDirectory },
    ): HistoryFilesPayload {
        val totals = longArrayOf(totalBytes, totalFileCount.toLong(), totalDirectoryCount.toLong())
        val flags = ByteArray(minOf(items.size, MAX_STORED_ITEMS)) { if (items[it].isDirectory) 1 else 0 }
        val count = RustRuntime.historyPayload(flags, totals)
        check(count in 0..flags.size)
        return HistoryFilesPayload(
            if (count == items.size) items else items.take(count), totals[0], totals[1].toInt(), totals[2].toInt(),
        )
    }

    fun encode(payload: HistoryFilesPayload): String {
        val fields = Array(payload.items.size * STRIDE) { "" }
        payload.items.forEachIndexed { index, item ->
            val i = index * STRIDE
            fields[i] = item.name
            fields[i + 1] = item.relativePath
            fields[i + 2] = item.sizeBytes.toString()
            fields[i + 3] = if (item.isDirectory) "1" else "0"
            fields[i + 4] = item.mimeType.orEmpty()
            fields[i + 5] = item.locationUri.orEmpty()
            fields[i + 6] = (item.origin as? HistoryFileOrigin.StandaloneDownload)?.bucket?.name.orEmpty()
            fields[i + 7] = item.uriAccess.wireValue
        }
        val totals = longArrayOf(payload.totalBytes, payload.totalFileCount.toLong(), payload.totalDirectoryCount.toLong())
        return checkNotNull(RustRuntime.historyEncode(fields, totals)).decodeToString()
    }

    fun decode(rawJson: String?): HistoryFilesPayload {
        if (rawJson.isNullOrBlank()) return HistoryFilesPayload.EMPTY
        return unpack(RustRuntime.historyDecode(arrayOf(rawJson.encodeToByteArray())).single())
    }

    internal fun unpack(packet: ByteArray?): HistoryFilesPayload {
        if (packet == null) return HistoryFilesPayload.EMPTY
        val items = PackedHistoryItems(packet)
        return HistoryFilesPayload(items, items.totalBytes, items.fileCount, items.directoryCount)
    }

    fun buildFileSearchText(items: List<HistoryFileItem>, peerDeviceName: String): String {
        val fields = Array(items.size * 2) { "" }
        items.forEachIndexed { i, item ->
            fields[i * 2] = item.name
            fields[i * 2 + 1] = item.relativePath
        }
        return RustRuntime.historySearch(fields, peerDeviceName)
    }

    fun classifyFileTransferType(payload: HistoryFilesPayload): HistoryContentType {
        val item = payload.items.firstOrNull()
        return HistoryContentType.fromDbValue(
            RustRuntime.historyKind(
                payload.totalFileCount, payload.totalDirectoryCount, item?.isDirectory == false, item?.isImage == true,
            ),
        )
    }

    fun classifyFileTransferType(items: List<HistoryFileItem>): HistoryContentType {
        return classifyFileTransferType(buildPayload(items, totalBytes = 0L))
    }
}
