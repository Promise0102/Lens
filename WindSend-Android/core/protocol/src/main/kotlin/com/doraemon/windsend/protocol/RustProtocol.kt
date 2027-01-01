package com.doraemon.windsend.protocol

/** JNI uses primitive metadata. Session and transfer owners retain their payloads and locks. */
object RustProtocol {
    init { System.loadLibrary("lumalink_android") }

    external fun request(
        kind: Int, device: ByteArray, timeIp: ByteArray, aad: ByteArray, path: ByteArray, meta: LongArray,
    ): ByteArray?
    external fun reply(kind: Int, code: Int, type: String, length: Long): Int
    external fun sendRpc(output: java.io.OutputStream, header: ByteArray, body: ByteArray): Boolean
    external fun tcpPlan(hint: Int, previous: Int, elapsed: Long): IntArray
    external fun tcpRecord(path: Int, failed: Boolean, previous: Int, elapsed: Long): Int
    external fun tcpLead(verified: Boolean, relay: Boolean, remaining: Int): Long
    external fun tcpRace(slot: Int, success: Boolean, remaining: Int, systemFirst: Boolean): Int
    external fun tcpRelease(winner: Int): Int
    external fun completion(event: Int, active: Boolean, published: Boolean, value: Boolean): Int
    external fun initialRoute(preference: Int, canRelay: Boolean, relayOnly: Boolean): Int
    external fun observeNetwork(
        current: Long, generation: Long, hasScan: Boolean, lastScan: Long, rediscovery: Boolean, scan: Long,
    ): Int
    external fun remainingMillis(expires: Long, now: Long): Int
    external fun relayBudget(mode: Int, attempt: Long, elapsed: Long, remaining: Long): Long
    external fun nextRoute(
        plan: Int, directFailed: Boolean, relayFailed: Boolean, auth: Boolean,
        lan: Boolean, auto: Boolean, trigger: Boolean,
    ): Int
    external fun pool(state: LongArray, event: Int, arg: Int, size: Int, healthy: Int, waiting: Int): Int
    external fun uploadInfo(bytes: Long, count: Int, paths: Array<String>?, dirs: Array<String>?): ByteArray?
    external fun downloadItems(paths: Array<String>, types: ByteArray, sizes: LongArray): Boolean
    external fun occupied(parents: Array<String>, directories: Array<String>): ByteArray
    external fun adjustedSize(total: Long, planned: Long, actual: Long): Long
    external fun averageRate(bytes: Long, elapsed: Long): Long
    external fun batch(sizes: LongArray, concurrency: Int, minimum: Long, download: Boolean): IntArray
    external fun work(
        state: LongArray, queue: IntArray, limit: Int, minimum: Long, returned: Boolean, actual: Long, seekable: Boolean,
    ): Int
    external fun finishFile(state: LongArray, download: Boolean, drain: Boolean): Int
    external fun rediscover(
        attempt: Int, uncertain: Boolean, trigger: Boolean, auto: Boolean, relayOnly: Boolean, lan: Boolean,
    ): Boolean
    external fun busyDelay(expansion: Boolean, retries: Int, elapsed: Long, budget: Long): Long
    external fun attach(state: LongArray, event: Int, now: Long, a: Long, b: Long, c: Long): Long
    external fun enqueue(
        next: LongArray, length: Int, image: Boolean, body: Int, events: Int, bytes: Int, images: Int,
    ): Long
    external fun prune(queue: LongArray, ack: Long, sizes: LongArray): Int
    external fun handshake(
        version: Int, expected: Int, sameSession: Boolean, text: Boolean, resume: Boolean, replay: Boolean,
    ): Int
    external fun closePolicy(code: String): Int
    external fun fatalConnect(kind: String, rejected: Boolean, unconfirmed: Boolean): Boolean
    external fun sessionStep(status: Int, event: Int, resume: Boolean): Int
    external fun retrySchedule(state: LongArray, wasActive: Boolean, woken: Boolean, steps: LongArray): Boolean
    external fun backoff(base: Long, jitter: Double, sample: Double): Long
    external fun chunks(size: Long, random: Boolean, concurrency: Int, minimum: Long): LongArray
    external fun progress(
        samples: LongArray, now: Long, bytes: Long, force: Boolean, intervalMs: Long, windowMs: Long,
    ): Long
    external fun fraction(bytes: Long, total: Long, done: Int, count: Int): Float
    external fun path(mode: Int, raw: ByteArray): ByteArray
    external fun media(name: ByteArray): Int
    external fun preferRelay(
        generation: Long, network: Long, relayOk: Boolean, failed: Boolean, checked: Long, now: Long, ttl: Long,
    ): Boolean
    external fun route(
        canRelay: Boolean, onlyRelay: Boolean, lan: Boolean, privateHost: Boolean,
        forceDirect: Boolean, recentFailure: Boolean,
    ): Int
    external fun decodeHeader(data: ByteArray): Array<String>?
    external fun encodeHeader(fields: Array<String>): ByteArray?
    external fun decodeText(data: ByteArray): Array<ByteArray>?
    external fun encodeText(plain: ByteArray, html: ByteArray?): ByteArray?
    external fun transfer(io: RangePort, start: Long, length: Long, capacity: Int): Boolean
    external fun prefixed(body: ByteArray, limit: Int): ByteArray?
    external fun headerLength(prefix: ByteArray, limit: Int): Int
}

/** The transfer loop borrows the caller's JVM buffer, never a native copy of the file. */
interface RangePort {
    fun read(position: Long, count: Int): Int
    fun write(position: Long, offset: Int, count: Int): Int
    fun progress(count: Int)
}
