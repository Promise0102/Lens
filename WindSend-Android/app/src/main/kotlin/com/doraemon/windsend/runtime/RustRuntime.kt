package com.doraemon.windsend.runtime

/** Platform snapshots in, actions out. No long-lived JNI references or native object handles. */
internal object RustRuntime {
    init { System.loadLibrary("lumalink_android") }

    external fun backupTransition(
        state: LongArray, event: Int, active: Boolean, working: Boolean, pending: Boolean, flag: Boolean,
    ): Int
    external fun transferPlan(event: Int, direction: Int, a: Int, b: Int, c: Int): IntArray
    external fun transfer(state: LongArray, event: Int, a: Long, b: Long): Int
    external fun cancelPlan(
        available: Array<String>, targets: Array<String>, device: Boolean, sameSession: Boolean,
    ): IntArray
    external fun serviceStart(session: Boolean, redelivered: Boolean, grants: Boolean): Int
    external fun service(state: LongArray, event: Int, start: Int, now: Long, flag: Boolean, count: Int): Int
    external fun inbox(service: Boolean, target: Boolean, same: Boolean, active: Boolean, force: Boolean): Int
    external fun present(background: Boolean, destination: Boolean, same: Boolean, current: Boolean): Int
    external fun syncTransition(previous: Int, next: Int, paused: Boolean, relay: Boolean): IntArray
    external fun session(exists: Boolean, closed: Boolean, recoverable: Boolean, manual: Boolean): Int
    external fun access(
        same: Boolean, disposed: Boolean, paused: Boolean, background: Boolean, unlocked: Boolean, visit: Boolean,
    ): Boolean
    external fun receipt(catchup: Boolean, same: Boolean, event: Long, ack: Long, running: Boolean): Int
    external fun record(background: Boolean, visible: Boolean, failed: Boolean, skipped: Boolean, image: Boolean): Int
    external fun timeline(sizes: IntArray, keep: Int, budget: Int)
    external fun pull(policy: ByteArray, missing: Boolean, valid: Boolean): Int
    external fun publication(empty: Boolean, verified: Boolean, timestamp: Long, requested: Long): Int
    external fun standalone(dirs: Int, files: Int, root: Boolean, committed: Int): Boolean
    external fun inlineLength(mime: ByteArray, size: Long, limit: Int): Int
    external fun inlineText(bytes: ByteArray): ByteArray?
    external fun completion(resumed: Boolean, revoked: Boolean, cancelled: Boolean, copy: Boolean): Int
    external fun evict(copies: ByteArray, capacity: Int): Int
    external fun createDownload(path: String, identity: ByteArray): Int
    external fun finishDownload(path: String, identity: ByteArray, remove: Boolean): Boolean
    external fun storageName(kind: Int, name: String, suffix: Int = 0, timestamp: Long = 0): String?
    external fun storageTarget(image: Boolean, files: String, images: String, modern: Boolean): Int
    external fun formEndpoint(host: String?, port: Int, optional: Boolean): Int
    external fun deviceName(name: String, existing: Array<String>, trim: Boolean): Int
    external fun validPackage(raw: String): Boolean
    external fun settingsCheck(name: String?, days: Int, count: Int, picker: String?, target: String?): Int
    external fun settingsMerge(restore: Boolean, dirty: Int, fields: IntArray?): Int
    external fun shortcutColor(input: String): Int
    external fun shortcutLabel(input: String, limit: Int, restore: Boolean): String?
    external fun availableName(name: String, existing: Array<String>): String
    external fun backupCheck(fields: Array<String>, meta: IntArray, created: Long, settings: Boolean): String
    external fun pullRecipient(policy: String, requested: String, ids: Array<String>): Int
    external fun restorePlan(
        fields: Array<String>, local: Int, meta: IntArray, update: Boolean, target: IntArray,
    ): Array<String>
    external fun historyPayload(directories: ByteArray, totals: LongArray): Int
    external fun historyEncode(items: Array<String>, totals: LongArray): ByteArray?
    external fun historyDecode(data: Array<ByteArray>): Array<ByteArray?>
    external fun historySearch(paths: Array<String>, peer: String): String
    external fun historyPin(pinned: Boolean): Array<String>
    external fun historyDelete(kind: Int, value: Long): Array<String>
    external fun historyOrphan(name: String, referenced: Boolean): Boolean
    external fun historyPage(tab: Int, direction: Int, peer: String, search: String, limit: Int, offset: Int): Array<String>
    external fun historyText(data: ByteArray, limits: IntArray): Boolean
    external fun historyReadable(kind: Int, body: Int, preview: Int, expected: Int): Int
    external fun historyRecord(kind: Int, incoming: Boolean, peer: String, size: Long, count: Int, dirs: Int): Int
    external fun historyRetention(days: Int, count: Int, now: Long, values: LongArray): Int
    external fun historyKind(count: Int, dirs: Int, singleFile: Boolean, image: Boolean): Int
    external fun tighter(days: Int, count: Int, oldDays: Int, oldCount: Int): Boolean
    external fun cleanupDue(state: LongArray, write: Boolean, now: Long, every: Int, interval: Long): Boolean
    external fun promotion(
        requested: Boolean, waiting: Boolean, leaving: Boolean, entries: LongArray, byteLimit: Long, fileLimit: Int,
    ): Int
    external fun focus(state: Int, event: Int): Int
}
