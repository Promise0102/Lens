package com.doraemon.windsend.protocol.sync

import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.crypto.HexEncoding
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.text.Normalizer

enum class ClipboardPayloadKind(val wireName: String) {
    TEXT_BUNDLE("textBundle"),
    IMAGE_PNG("imagePng"),
    ;

    companion object {
        private val byWireName = entries.associateBy(ClipboardPayloadKind::wireName)

        fun fromWire(value: String): ClipboardPayloadKind {
            return byWireName[value]
                ?: throw ProtocolException.Framing("Unknown clipboard payloadKind: '$value'")
        }
    }
}

enum class ClipboardObservationSource {
    FOREGROUND_WATCHER,
    MANUAL_INPUT,
    MANUAL_CLIPBOARD_PUSH,
    FOREGROUND_CATCH_UP,
}

data class TextBundle(
    val plainText: String,
    val html: String? = null,
) {
    fun normalizedPlainText(): String = normalizePlainText(plainText)

    fun fingerprint(): ClipboardFingerprint.Text {
        return ClipboardFingerprint.Text(
            plainTextKey = sha256Hex(normalizedPlainText().toByteArray(StandardCharsets.UTF_8)),
            // Intentionally omitted until desktop and mobile share a canonical HTML5 fragment
            // normalizer, matching `windSend-rs/src/sync/clipboard_domain.rs`.
            htmlKey = null,
        )
    }

    companion object {
        private const val UTF8_BOM: Char = '\uFEFF'

        fun normalizePlainText(value: String): String {
            val withoutBom = if (value.startsWith(UTF8_BOM)) value.substring(1) else value
            val canonicalNewlines = withoutBom
                .replace("\r\n", "\n")
                .replace('\r', '\n')
            return Normalizer.normalize(canonicalNewlines, Normalizer.Form.NFC)
        }
    }
}

/**
 * Optional platform-provided image normalizer converting encoded PNG bytes into canonical pixel
 * bytes (`width_le4 + height_le4 + rgba_pixels`) so re-encoded PNGs produce identical fingerprints
 * across desktop and Android. Pure JVM defaults to raw PNG bytes.
 */
fun interface ImagePixelNormalizer {
    fun normalizePngToCanonicalBytes(pngBytes: ByteArray): ByteArray?

    companion object {
        val RawBytesOnly: ImagePixelNormalizer = ImagePixelNormalizer { null }
    }
}

sealed interface ClipboardPayload {
    val kind: ClipboardPayloadKind

    fun fingerprint(
        imageNormalizer: ImagePixelNormalizer = ImagePixelNormalizer.RawBytesOnly,
    ): ClipboardFingerprint

    data class Text(val bundle: TextBundle) : ClipboardPayload {
        override val kind: ClipboardPayloadKind = ClipboardPayloadKind.TEXT_BUNDLE

        override fun fingerprint(imageNormalizer: ImagePixelNormalizer): ClipboardFingerprint =
            bundle.fingerprint()
    }

    class ImagePng(bytes: ByteArray) : ClipboardPayload {
        val bytes: ByteArray = bytes.copyOf()

        override val kind: ClipboardPayloadKind = ClipboardPayloadKind.IMAGE_PNG

        val byteSize: Int get() = bytes.size

        override fun fingerprint(imageNormalizer: ImagePixelNormalizer): ClipboardFingerprint {
            val canonical = runCatching { imageNormalizer.normalizePngToCanonicalBytes(bytes) }.getOrNull()
            val hashInput = canonical ?: bytes
            return ClipboardFingerprint.Image(imageKey = sha256Hex(hashInput))
        }

        override fun equals(other: Any?): Boolean {
            if (this === other) return true
            if (other !is ImagePng) return false
            return bytes.contentEquals(other.bytes)
        }

        override fun hashCode(): Int = bytes.contentHashCode()

        override fun toString(): String = "ImagePng(byteSize=${bytes.size})"
    }
}

sealed interface ClipboardFingerprint {
    val stableKey: String
    val payloadKind: ClipboardPayloadKind

    fun semanticallyMatches(other: ClipboardFingerprint): Boolean

    data class Text(
        val plainTextKey: String,
        val htmlKey: String? = null,
    ) : ClipboardFingerprint {
        override val stableKey: String get() = plainTextKey
        override val payloadKind: ClipboardPayloadKind = ClipboardPayloadKind.TEXT_BUNDLE

        override fun semanticallyMatches(other: ClipboardFingerprint): Boolean {
            if (other !is Text || plainTextKey != other.plainTextKey) return false
            return if (htmlKey != null && other.htmlKey != null) {
                htmlKey == other.htmlKey
            } else {
                true
            }
        }
    }

    data class Image(
        val imageKey: String,
    ) : ClipboardFingerprint {
        override val stableKey: String get() = imageKey
        override val payloadKind: ClipboardPayloadKind = ClipboardPayloadKind.IMAGE_PNG

        override fun semanticallyMatches(other: ClipboardFingerprint): Boolean {
            return other is Image && imageKey == other.imageKey
        }
    }
}

data class ClipboardSnapshot(
    val payload: ClipboardPayload,
    val fingerprint: ClipboardFingerprint,
    val observedAtEpochMs: Long,
    val source: ClipboardObservationSource,
) {
    companion object {
        fun of(
            payload: ClipboardPayload,
            source: ClipboardObservationSource,
            observedAtEpochMs: Long = System.currentTimeMillis(),
            imageNormalizer: ImagePixelNormalizer = ImagePixelNormalizer.RawBytesOnly,
        ): ClipboardSnapshot {
            return ClipboardSnapshot(
                payload = payload,
                fingerprint = payload.fingerprint(imageNormalizer),
                observedAtEpochMs = observedAtEpochMs,
                source = source,
            )
        }
    }
}

/**
 * Encodes and decodes `Event` frame bodies matching `windSend-rs/src/sync/clipboard_domain.rs`.
 */
object ClipboardPayloadCodec {
    fun encodeBody(payload: ClipboardPayload): ByteArray = when (payload) {
        is ClipboardPayload.Text -> RustProtocol.encodeText(
            payload.bundle.plainText.encodeToByteArray(), payload.bundle.html?.encodeToByteArray(),
        ) ?: throw ProtocolException.Framing("Could not encode textBundle")
        is ClipboardPayload.ImagePng -> payload.bytes.copyOf()
    }

    fun decodeBody(kind: ClipboardPayloadKind, body: ByteArray): ClipboardPayload = when (kind) {
        ClipboardPayloadKind.TEXT_BUNDLE -> {
            val fields = RustProtocol.decodeText(body)
                ?: throw ProtocolException.Framing("Malformed textBundle JSON body")
            ClipboardPayload.Text(TextBundle(fields[0].decodeToString(), fields.getOrNull(1)?.decodeToString()))
        }
        ClipboardPayloadKind.IMAGE_PNG -> ClipboardPayload.ImagePng(body)
    }
}

private fun sha256Hex(bytes: ByteArray): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
    return HexEncoding.encode(digest)
}
