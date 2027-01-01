package com.doraemon.windsend.history

import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.DatabaseErrorHandler
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteDatabaseCorruptException
import android.database.sqlite.SQLiteOpenHelper
import com.doraemon.windsend.diagnostics.DiagnosticErrorKind
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.runtime.RustRuntime
import java.io.File

/**
 * Strictly lazy Android `SQLiteOpenHelper` implementation of [TransferHistoryStore].
 *
 * Cold-start contract:
 * - Constructing this class performs zero disk I/O and never touches `SQLiteOpenHelper`.
 * - The SQLite database is only opened when a transfer actually records history or when the user
 *   opens the Transfer History screen, always off the main thread.
 * - Uses WAL mode so background writes never stall UI reads, and excludes `inline_text` from list
 *   projections to keep `CursorWindow` allocation minimal.
 */
class SqliteTransferHistoryStore(
    private val context: Context,
    private val diagnostics: DiagnosticRecorder,
    private val databaseName: String = DATABASE_NAME,
) : TransferHistoryStore {
    private val openLock = Any()

    @Volatile
    private var helper: HistoryOpenHelper? = null

    private fun getOrCreateHelper(): HistoryOpenHelper {
        helper?.let { return it }
        return synchronized(openLock) {
            helper ?: HistoryOpenHelper(
                context = context.applicationContext,
                dbName = databaseName,
                errorHandler = DatabaseErrorHandler { corruptDb ->
                    recoverCorruptedFile(corruptDb.path, reason = "sqlite_error_handler")
                },
            ).also { created ->
                created.setWriteAheadLoggingEnabled(true)
                helper = created
            }
        }
    }

    private fun <T> withWritableDatabase(block: (SQLiteDatabase) -> T): T {
        return try {
            block(getOrCreateHelper().writableDatabase)
        } catch (err: SQLiteDatabaseCorruptException) {
            resetAfterCorruption(err)
            block(getOrCreateHelper().writableDatabase)
        }
    }

    private fun <T> withReadableDatabase(block: (SQLiteDatabase) -> T): T {
        return try {
            block(getOrCreateHelper().readableDatabase)
        } catch (err: SQLiteDatabaseCorruptException) {
            resetAfterCorruption(err)
            block(getOrCreateHelper().readableDatabase)
        }
    }

    private fun resetAfterCorruption(err: Throwable) {
        synchronized(openLock) {
            val dbPath = context.applicationContext.getDatabasePath(databaseName).absolutePath
            runCatching { helper?.close() }
            helper = null
            recoverCorruptedFile(dbPath, reason = err.javaClass.simpleName)
        }
    }

    private fun recoverCorruptedFile(dbPath: String, reason: String) {
        val dbFile = File(dbPath)
        val backedUp = if (dbFile.isFile) {
            val backup = File("${dbFile.absolutePath}.corrupt.${System.currentTimeMillis()}")
            runCatching { dbFile.copyTo(backup, overwrite = true); true }.getOrDefault(false)
        } else {
            false
        }
        runCatching { SQLiteDatabase.deleteDatabase(dbFile) }
        diagnostics.record(
            level = DiagnosticLevel.ERROR,
            stage = DiagnosticStage.STORAGE,
            event = "history.db.corrupt_recovered",
            errorKind = DiagnosticErrorKind.IO_SOURCE,
            fields = mapOf(
                "backedUp" to backedUp.toString(),
                "reason" to reason,
            ),
        )
    }

    override fun insert(record: NewHistoryRecord): Long = withWritableDatabase { db ->
        val values = ContentValues().apply {
            put(COL_CREATED_AT_MS, record.createdAtEpochMs)
            put(COL_DIRECTION, record.direction.dbValue)
            put(COL_CONTENT_TYPE, record.contentType.dbValue)
            put(COL_PEER_DEVICE_ID, record.peerDeviceId)
            put(COL_PEER_DEVICE_NAME, record.peerDeviceName)
            put(COL_DATA_SIZE_BYTES, record.dataSizeBytes.coerceAtLeast(0L))
            put(COL_IS_PINNED, 0)
            putNull(COL_PIN_ORDER)
            if (record.textPreview != null) put(COL_TEXT_PREVIEW, record.textPreview) else putNull(COL_TEXT_PREVIEW)
            if (record.inlineText != null) put(COL_INLINE_TEXT, record.inlineText) else putNull(COL_INLINE_TEXT)
            if (record.textCharCount != null) put(COL_TEXT_CHAR_COUNT, record.textCharCount) else putNull(COL_TEXT_CHAR_COUNT)
            if (record.payloadFileName != null) put(COL_PAYLOAD_FILE_NAME, record.payloadFileName) else putNull(COL_PAYLOAD_FILE_NAME)
            if (record.filesJson != null) put(COL_FILES_JSON, record.filesJson) else putNull(COL_FILES_JSON)
            put(COL_SEARCH_TEXT, record.searchText)
            if (record.diagnosticOpId != null) put(COL_DIAGNOSTIC_OP_ID, record.diagnosticOpId) else putNull(COL_DIAGNOSTIC_OP_ID)
        }
        db.insertOrThrow(TABLE_HISTORY, null, values)
    }

    override fun queryPage(query: HistoryQuery): HistoryPageResult = withReadableDatabase { db ->
        val plan = RustRuntime.historyPage(
            query.tab.ordinal, query.direction.toDirectionOrNull()?.dbValue ?: -1,
            query.peerDeviceId.orEmpty(), query.searchQuery, query.limit, query.offset,
        )
        // The Rust query contains placeholders only. Never interpolate a peer or search term.
        val sql = "SELECT $LIST_COLUMNS FROM $TABLE_HISTORY ${plan.first()}"
        val pageSize = plan[plan.size - 2].toLong() - 1
        val rows = HistoryPageWindow()
        db.rawQuery(sql, plan.copyOfRange(1, plan.size)).use { cursor ->
            while (cursor.moveToNext()) {
                if (rows.size.toLong() == pageSize) return@withReadableDatabase rows.finish(true)
                rows.add(readEntry(cursor, includeInlineText = false), cursor.getString(12))
            }
        }
        rows.finish(false)
    }

    override fun getById(id: Long): TransferHistoryEntry? = withReadableDatabase { db ->
        val sql = """
            SELECT $DETAIL_COLUMNS
            FROM $TABLE_HISTORY
            WHERE $COL_ID = ?
            LIMIT 1
        """.trimIndent()
        db.rawQuery(sql, arrayOf(id.toString())).use { cursor ->
            if (cursor.moveToFirst()) readEntry(cursor, includeInlineText = true) else null
        }
    }

    override fun getIncomingByOperation(opId: String): TransferHistoryEntry? = withReadableDatabase { db ->
        val sql = """
            SELECT $DETAIL_COLUMNS
            FROM $TABLE_HISTORY
            WHERE $COL_DIAGNOSTIC_OP_ID = ? AND $COL_DIRECTION = ?
            ORDER BY $COL_ID DESC
            LIMIT 1
        """.trimIndent()
        db.rawQuery(sql, arrayOf(opId, HistoryDirection.INCOMING.dbValue.toString())).use { cursor ->
            if (cursor.moveToFirst()) readEntry(cursor, includeInlineText = true) else null
        }
    }

    override fun getDistinctPeers(): List<HistoryPeerOption> = withReadableDatabase { db ->
        val sql = """
            SELECT $COL_PEER_DEVICE_ID, $COL_PEER_DEVICE_NAME
            FROM $TABLE_HISTORY
            WHERE $COL_ID IN (
                SELECT MAX($COL_ID) FROM $TABLE_HISTORY GROUP BY $COL_PEER_DEVICE_ID
            )
            ORDER BY $COL_CREATED_AT_MS DESC, $COL_ID DESC
        """.trimIndent()
        val peers = ArrayList<HistoryPeerOption>()
        db.rawQuery(sql, null).use { cursor ->
            while (cursor.moveToNext()) {
                val id = cursor.getString(0) ?: continue
                if (id.isBlank()) continue
                val name = cursor.getString(1).orEmpty()
                peers.add(HistoryPeerOption(deviceId = id, snapshotName = name))
            }
        }
        peers
    }

    private inline fun <T> SQLiteDatabase.writeTransaction(action: () -> T): T {
        beginTransaction()
        try {
            val result = action()
            setTransactionSuccessful()
            return result
        } finally {
            endTransaction()
        }
    }

    override fun setPinned(id: Long, pinned: Boolean): Boolean = withWritableDatabase { db ->
        val plan = RustRuntime.historyPin(pinned)
        db.writeTransaction {
            val updated = db.compileStatement(plan.first()).use {
                it.bindLong(1, id)
                it.executeUpdateDelete() > 0
            }
            if (updated && plan.size > 1) {
                // Materialize before updating. A CursorWindow may reload while ranks change.
                val ids = db.rawQuery(plan[1], arrayOf(id.toString())).use { cursor ->
                    buildList { while (cursor.moveToNext()) add(cursor.getLong(0)) }
                }
                if (ids.isNotEmpty()) db.compileStatement(plan[2]).use { statement ->
                    ids.forEachIndexed { index, row ->
                        statement.bindDouble(1, (index + 1).toDouble())
                        statement.bindLong(2, row)
                        statement.executeUpdateDelete()
                    }
                }
            }
            updated
        }
    }

    private enum class Removal { ENTRY, UNPINNED, ALL, EXPIRED, EXCESS }

    override fun deleteById(id: Long) = deleteRecords(Removal.ENTRY, id)

    override fun deleteAll(includePinned: Boolean) =
        deleteRecords(if (includePinned) Removal.ALL else Removal.UNPINNED)

    override fun deleteExpired(cutoffEpochMs: Long) = deleteRecords(Removal.EXPIRED, cutoffEpochMs)

    override fun deleteExcess(maxUnpinnedCount: Int) = deleteRecords(Removal.EXCESS, maxUnpinnedCount.toLong())

    private fun deleteRecords(kind: Removal, value: Long = 0L) = withWritableDatabase { db ->
        val plan = RustRuntime.historyDelete(kind.ordinal, value)
        val (probe, collect, predicate) = plan
        val args = plan.copyOfRange(3, plan.size)
        // A no-op retention probe avoids starting a write transaction. The
        // authoritative selection and deletion share the same lock and binds.
        if (probe.isNotEmpty() && !db.rawQuery(probe, args).use { it.moveToFirst() }) {
            return@withWritableDatabase HistoryDeletionBatch(0, emptyList())
        }
        db.writeTransaction {
            val ids = HashSet<Long>()
            val files = ArrayList<String>()
            db.rawQuery(collect, args).use { cursor ->
                while (cursor.moveToNext()) {
                    if (!cursor.isNull(0)) ids.add(cursor.getLong(0))
                    cursor.getString(1)?.takeIf { it.isNotBlank() }?.let(files::add)
                }
            }
            HistoryDeletionBatch(db.delete(TABLE_HISTORY, predicate, args), files, ids)
        }
    }

    override fun listReferencedPayloadFiles(): Set<String> = withReadableDatabase { db ->
        val result = HashSet<String>()
        val sql = "SELECT DISTINCT $COL_PAYLOAD_FILE_NAME FROM $TABLE_HISTORY WHERE $COL_PAYLOAD_FILE_NAME IS NOT NULL"
        db.rawQuery(sql, null).use { cursor ->
            while (cursor.moveToNext()) {
                cursor.getString(0)?.takeIf { it.isNotBlank() }?.let(result::add)
            }
        }
        result
    }

    private fun readEntry(cursor: Cursor, includeInlineText: Boolean): TransferHistoryEntry {
        val id = cursor.getLong(0)
        val createdAtMs = cursor.getLong(1)
        val direction = HistoryDirection.fromDbValue(cursor.getInt(2))
        val contentType = HistoryContentType.fromDbValue(cursor.getInt(3))
        val peerDeviceId = cursor.getString(4).orEmpty()
        val peerDeviceName = cursor.getString(5).orEmpty()
        val dataSizeBytes = cursor.getLong(6)
        val isPinned = cursor.getInt(7) != 0
        val pinOrder = if (cursor.isNull(8)) null else cursor.getDouble(8)
        val textPreview = if (cursor.isNull(9)) null else cursor.getString(9)
        val textCharCount = if (cursor.isNull(10)) null else cursor.getInt(10)
        val payloadFileName = if (cursor.isNull(11)) null else cursor.getString(11)
        val diagnosticOpId = if (cursor.isNull(13)) null else cursor.getString(13)
        val inlineText = if (includeInlineText && !cursor.isNull(14)) cursor.getString(14) else null

        return TransferHistoryEntry(
            id = id,
            createdAtEpochMs = createdAtMs,
            direction = direction,
            contentType = contentType,
            peerDeviceId = peerDeviceId,
            peerDeviceName = peerDeviceName,
            dataSizeBytes = dataSizeBytes,
            isPinned = isPinned,
            pinOrder = pinOrder,
            textPreview = textPreview,
            inlineText = inlineText,
            textCharCount = textCharCount,
            payloadFileName = payloadFileName,
            filesPayload = if (includeInlineText) HistoryFilesCodec.decode(cursor.getString(12))
                else HistoryFilesPayload.EMPTY,
            diagnosticOpId = diagnosticOpId,
        )
    }

    private class HistoryOpenHelper(
        context: Context,
        dbName: String,
        errorHandler: DatabaseErrorHandler,
    ) : SQLiteOpenHelper(context, dbName, null, SCHEMA_VERSION, errorHandler) {
        override fun onConfigure(db: SQLiteDatabase) {
            super.onConfigure(db)
            db.enableWriteAheadLogging()
            db.execSQL("PRAGMA synchronous = NORMAL")
        }

        override fun onCreate(db: SQLiteDatabase) {
            db.execSQL(
                """
                CREATE TABLE $TABLE_HISTORY (
                    $COL_ID INTEGER PRIMARY KEY AUTOINCREMENT,
                    $COL_CREATED_AT_MS INTEGER NOT NULL,
                    $COL_DIRECTION INTEGER NOT NULL,
                    $COL_CONTENT_TYPE INTEGER NOT NULL,
                    $COL_PEER_DEVICE_ID TEXT NOT NULL,
                    $COL_PEER_DEVICE_NAME TEXT NOT NULL,
                    $COL_DATA_SIZE_BYTES INTEGER NOT NULL DEFAULT 0,
                    $COL_IS_PINNED INTEGER NOT NULL DEFAULT 0,
                    $COL_PIN_ORDER REAL,
                    $COL_TEXT_PREVIEW TEXT,
                    $COL_INLINE_TEXT TEXT,
                    $COL_TEXT_CHAR_COUNT INTEGER,
                    $COL_PAYLOAD_FILE_NAME TEXT,
                    $COL_FILES_JSON TEXT,
                    $COL_SEARCH_TEXT TEXT NOT NULL DEFAULT '',
                    $COL_DIAGNOSTIC_OP_ID TEXT
                )
                """.trimIndent(),
            )
            db.execSQL(
                "CREATE INDEX idx_history_sort ON $TABLE_HISTORY ($COL_IS_PINNED DESC, $COL_PIN_ORDER DESC, $COL_CREATED_AT_MS DESC, $COL_ID DESC)",
            )
            db.execSQL(
                "CREATE INDEX idx_history_type_created ON $TABLE_HISTORY ($COL_CONTENT_TYPE, $COL_CREATED_AT_MS DESC)",
            )
            db.execSQL(
                "CREATE INDEX idx_history_peer_created ON $TABLE_HISTORY ($COL_PEER_DEVICE_ID, $COL_CREATED_AT_MS DESC)",
            )
            db.execSQL(
                "CREATE INDEX idx_history_unpinned_created ON $TABLE_HISTORY ($COL_IS_PINNED, $COL_CREATED_AT_MS ASC)",
            )
        }

        override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) = Unit
    }

    companion object {
        const val DATABASE_NAME: String = "transfer_history.db"
        private const val SCHEMA_VERSION: Int = 1
        private const val TABLE_HISTORY: String = "transfer_history"

        private const val COL_ID = "id"
        private const val COL_CREATED_AT_MS = "created_at_ms"
        private const val COL_DIRECTION = "direction"
        private const val COL_CONTENT_TYPE = "content_type"
        private const val COL_PEER_DEVICE_ID = "peer_device_id"
        private const val COL_PEER_DEVICE_NAME = "peer_device_name"
        private const val COL_DATA_SIZE_BYTES = "data_size_bytes"
        private const val COL_IS_PINNED = "is_pinned"
        private const val COL_PIN_ORDER = "pin_order"
        private const val COL_TEXT_PREVIEW = "text_preview"
        private const val COL_INLINE_TEXT = "inline_text"
        private const val COL_TEXT_CHAR_COUNT = "text_char_count"
        private const val COL_PAYLOAD_FILE_NAME = "payload_file_name"
        private const val COL_FILES_JSON = "files_json"
        private const val COL_SEARCH_TEXT = "search_text"
        private const val COL_DIAGNOSTIC_OP_ID = "diagnostic_op_id"

        private val LIST_COLUMNS: String = listOf(
            COL_ID,
            COL_CREATED_AT_MS,
            COL_DIRECTION,
            COL_CONTENT_TYPE,
            COL_PEER_DEVICE_ID,
            COL_PEER_DEVICE_NAME,
            COL_DATA_SIZE_BYTES,
            COL_IS_PINNED,
            COL_PIN_ORDER,
            COL_TEXT_PREVIEW,
            COL_TEXT_CHAR_COUNT,
            COL_PAYLOAD_FILE_NAME,
            COL_FILES_JSON,
            COL_DIAGNOSTIC_OP_ID,
        ).joinToString(", ")

        private val DETAIL_COLUMNS: String = "$LIST_COLUMNS, $COL_INLINE_TEXT"

        internal fun escapeLikePattern(raw: String): String =
            RustRuntime.historyPage(-1, -1, "", raw, 1, 0).single()
    }
}
