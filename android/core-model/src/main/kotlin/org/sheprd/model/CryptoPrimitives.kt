package org.sheprd.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.Base64

/** Shared JSON codec matching the daemon's lenient forward-compatible serde wire format. */
val SheprdJson: Json = Json {
    ignoreUnknownKeys = true
    encodeDefaults = false
    explicitNulls = false
    isLenient = true
}

/** Unpadded RFC 4648 Section 5 base64url encoding/decoding used across pairing, sessions, and relays. */
object Base64Url {
    private val encoder = Base64.getUrlEncoder().withoutPadding()
    private val decoder = Base64.getUrlDecoder()

    fun encode(data: ByteArray): String = encoder.encodeToString(data)

    fun decode(text: String): ByteArray? {
        if (text.isEmpty()) return ByteArray(0)
        if (text.any { it == '+' || it == '/' || it == '=' || it.isWhitespace() }) return null
        return try {
            decoder.decode(text)
        } catch (_: IllegalArgumentException) {
            null
        }
    }
}

/**
 * SHA-256 fingerprint of a paired computer's self-signed CA certificate (64 uppercase hex digits).
 */
@Serializable(with = Fingerprint.Serializer::class)
data class Fingerprint(val hex: String) {
    val bytes: ByteArray
        get() = ByteArray(32) { i -> hex.substring(i * 2, i * 2 + 2).toInt(16).toByte() }

    /** Short human-readable form (first 8 hex characters grouped 4-4). */
    val short: String get() = "${hex.substring(0, 4)} ${hex.substring(4, 8)}"

    /** Returns the index of the certificate in [derChain] matching this SHA-256, or null. */
    fun matchIndex(derChain: List<ByteArray>): Int? {
        val target = bytes
        val digest = MessageDigest.getInstance("SHA-256")
        derChain.forEachIndexed { idx, der ->
            digest.reset()
            if (digest.digest(der).contentEquals(target)) return idx
        }
        return null
    }

    object Serializer : KSerializer<Fingerprint> {
        override val descriptor = PrimitiveSerialDescriptor("Fingerprint", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: Fingerprint) = encoder.encodeString(value.hex)
        override fun deserialize(decoder: Decoder): Fingerprint {
            val raw = decoder.decodeString()
            return parse(raw) ?: throw IllegalArgumentException("Invalid CA fingerprint: $raw")
        }
    }

    companion object {
        fun parse(text: String): Fingerprint? {
            val clean = text.trim().replace(":", "").replace(" ", "").uppercase()
            if (clean.length != 64) return null
            if (!clean.all { it in '0'..'9' || it in 'A'..'F' }) return null
            return Fingerprint(clean)
        }

        fun fromCertificateDer(der: ByteArray): Fingerprint {
            val hash = MessageDigest.getInstance("SHA-256").digest(der)
            val hex = hash.joinToString("") { "%02X".format(it) }
            return Fingerprint(hex)
        }
    }
}

/**
 * The pairing QR Sheprd shows: `https://ADDRESS:PORT/pair#t=TOKEN&fp=FINGERPRINT`.
 * Token and fingerprint sit in the fragment so they never reach server logs.
 */
data class PairingLink(
    val origin: String,
    val token: String,
    val fingerprint: Fingerprint,
) {
    sealed class ParseError(message: String) : Exception(message) {
        class NotAUrl : ParseError("Not a valid URL")
        class NotHttps : ParseError("Pairing link must use HTTPS without credentials")
        class NotThePairingPage : ParseError("Link is not a Sheprd pairing URL (/pair)")
        class MissingToken : ParseError("Pairing link is missing a valid token")
        class MissingFingerprint : ParseError("Pairing link is missing a valid CA fingerprint")
    }

    companion object {
        fun parse(text: String): PairingLink {
            val uri = try {
                URI(text.trim())
            } catch (_: Exception) {
                throw ParseError.NotAUrl()
            }
            val host = uri.host?.takeIf { it.isNotEmpty() } ?: throw ParseError.NotAUrl()
            if (uri.scheme?.lowercase() != "https" || uri.userInfo != null) {
                throw ParseError.NotHttps()
            }
            if (uri.path != "/pair") throw ParseError.NotThePairingPage()

            val params = parseFragmentQuery(uri.rawFragment.orEmpty())
            val token = params["t"]?.takeIf { it.isNotEmpty() && Base64Url.decode(it) != null }
                ?: throw ParseError.MissingToken()
            val fp = params["fp"]?.let { Fingerprint.parse(it) }
                ?: throw ParseError.MissingFingerprint()

            val hostPart = if (host.contains(":") && !host.startsWith("[")) "[$host]" else host
            val portPart = if (uri.port != -1) ":${uri.port}" else ""
            return PairingLink(origin = "https://$hostPart$portPart", token = token, fingerprint = fp)
        }

        private fun parseFragmentQuery(raw: String): Map<String, String> {
            if (raw.isEmpty()) return emptyMap()
            return buildMap {
                for (pair in raw.split("&")) {
                    val eq = pair.indexOf('=')
                    if (eq > 0) {
                        val key = URLDecoder.decode(pair.substring(0, eq), "UTF-8")
                        val value = URLDecoder.decode(pair.substring(eq + 1), "UTF-8")
                        put(key, value)
                    }
                }
            }
        }
    }
}

/**
 * Signed session challenge message: `herdr-remote-session\0` || 32-byte decoded nonce.
 * Domain separation ensures the device key signature means nothing outside session auth.
 */
object SessionMessage {
    val PREFIX: ByteArray = "herdr-remote-session\u0000".toByteArray(Charsets.UTF_8)

    class InvalidNonceException : Exception("Challenge nonce must be 32 base64url-encoded bytes")

    fun bytes(nonce: String): ByteArray {
        val decoded = Base64Url.decode(nonce)
        if (decoded == null || decoded.size != 32) throw InvalidNonceException()
        return PREFIX + decoded
    }
}

/**
 * Deep link into a chat (`herdr-remote://chat?id=FINGERPRINT&computer=NAME&pane=PANE`).
 */
data class ChatLink(
    val fingerprintPrefix: String?,
    val computer: String?,
    val pane: String,
) {
    fun toUriString(): String = buildString {
        append("herdr-remote://chat?pane=").append(encodeQuery(pane))
        if (!fingerprintPrefix.isNullOrEmpty()) append("&id=").append(encodeQuery(fingerprintPrefix))
        if (!computer.isNullOrEmpty()) append("&computer=").append(encodeQuery(computer))
    }

    private fun encodeQuery(value: String): String =
        URLEncoder.encode(value, "UTF-8").replace("+", "%20")

    companion object {
        fun parse(raw: String): ChatLink? {
            val uri = try { URI(raw) } catch (_: Exception) { return null }
            val scheme = uri.scheme?.lowercase()
            if (scheme != "herdr-remote" && scheme != "sheprd") return null
            if (uri.host?.lowercase() != "chat") return null
            val params = uri.rawQuery.orEmpty().split("&").mapNotNull { part ->
                val idx = part.indexOf('=')
                if (idx > 0) {
                    URLDecoder.decode(part.substring(0, idx), "UTF-8") to
                        URLDecoder.decode(part.substring(idx + 1), "UTF-8")
                } else null
            }.toMap()
            val pane = params["pane"]?.takeIf { it.isNotBlank() } ?: return null
            return ChatLink(
                fingerprintPrefix = params["id"]?.takeIf { it.isNotBlank() },
                computer = params["computer"]?.takeIf { it.isNotBlank() },
                pane = pane,
            )
        }
    }
}
