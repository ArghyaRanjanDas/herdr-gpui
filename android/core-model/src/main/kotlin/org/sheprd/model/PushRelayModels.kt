package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.security.MessageDigest
import java.security.SecureRandom

/**
 * Which push relay environment (production or sandbox) this build attests to.
 * Hosts are compiled in so no computer or payload can redirect pushes elsewhere.
 */
@Serializable
enum class PushRelayEnvironment(val wireName: String, val host: String) {
    @SerialName("production")
    PRODUCTION("production", "push.sheprd.org"),

    @SerialName("sandbox")
    SANDBOX("sandbox", "push-sandbox.sheprd.org");

    fun url(path: String): String = "https://$host$path"
}

@Serializable
enum class PushRelayPlatform(val wireName: String) {
    @SerialName("apns")
    APNS("apns"),

    @SerialName("fcm")
    FCM("fcm"),
}

@Serializable
enum class PushRelayKind(val wireName: String) {
    @SerialName("activity")
    ACTIVITY("activity"),

    @SerialName("alert")
    ALERT("alert"),

    @SerialName("push_to_start")
    PUSH_TO_START("push_to_start"),
}

/** Response from `POST /v1/attest` or `POST /v1/attest/android`. */
@Serializable
data class PushRelayIssued(
    val credential: String,
    @SerialName("expires_s") val expiresS: Long,
    @SerialName("relay_key_id") val relayKeyId: String,
    @SerialName("relay_key") val relayKey: String,
)

/**
 * Validated push relay credential and relay public key persisted on the phone.
 * Used locally to mint sealed handles (`KEY_ID "." base64url(seal(json, HANDLE_INFO))`)
 * without ever revealing the raw push token to any paired computer.
 */
@Serializable
data class PushRelayCredential(
    val credential: String,
    val environment: PushRelayEnvironment,
    val expiresS: Long,
    val relayKeyId: String,
    val relayKey: String,
    val platform: PushRelayPlatform = PushRelayPlatform.FCM,
) {
    fun isValid(nowS: Long): Boolean = nowS < expiresS

    fun needsRenewal(nowS: Long): Boolean = nowS >= (expiresS - RENEWAL_S)

    /**
     * Mints a sealed push relay handle for [token], sealed to [relayKey] under [NotificationSeal.HANDLE_INFO].
     * For APNs handles, `"platform"` is omitted for byte-for-byte parity with iOS `handle.json`.
     * For Android FCM handles, `"platform": "fcm"` is included.
     */
    fun handle(
        token: String,
        kind: PushRelayKind,
        platform: PushRelayPlatform = this.platform,
        group: String? = null,
        slot: String? = null,
        id: String = newHandleId(),
        ephemeral: NotificationSeal.P256KeyPair = NotificationSeal.P256KeyPair.generate(),
        nonce: ByteArray? = null,
    ): String {
        val cleanToken = when (platform) {
            PushRelayPlatform.APNS -> {
                val lower = token.trim().lowercase()
                require(lower.length % 2 == 0 && lower.length in 32..512 && lower.all { it in '0'..'9' || it in 'a'..'f' }) {
                    "Invalid APNs token"
                }
                lower
            }
            PushRelayPlatform.FCM -> {
                val trimmed = token.trim()
                require(trimmed.length in 16..512 && trimmed.all { it.code in 0x21..0x7e }) {
                    "Invalid FCM registration token"
                }
                trimmed
            }
        }
        val relayPub = Base64Url.decode(relayKey)
            ?: throw IllegalArgumentException("Invalid base64url relay public key")
        require(NotificationSeal.isValidPublicPoint(relayPub)) { "Invalid relay public key" }

        // Sorted keys matching iOS `JSONEncoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]`
        val json = buildJsonObject {
            put("credential", credential)
            if (group != null) put("group", group)
            put("id", id)
            put("kind", kind.wireName)
            if (platform == PushRelayPlatform.FCM) {
                put("platform", platform.wireName)
            }
            if (slot != null) put("slot", slot)
            put("token", cleanToken)
        }
        val plaintext = json.toString().encodeToByteArray()
        val sealed = if (nonce != null) {
            NotificationSeal.seal(plaintext, relayPub, NotificationSeal.HANDLE_INFO, ephemeral, nonce)
        } else {
            NotificationSeal.seal(plaintext, relayPub, NotificationSeal.HANDLE_INFO, ephemeral)
        }
        return "$relayKeyId.${Base64Url.encode(sealed)}"
    }

    companion object {
        const val RENEWAL_S: Long = 7L * 24 * 60 * 60
        private val rng = SecureRandom()

        fun fromIssued(
            issued: PushRelayIssued,
            environment: PushRelayEnvironment,
            platform: PushRelayPlatform = PushRelayPlatform.FCM,
        ): PushRelayCredential {
            val point = Base64Url.decode(issued.relayKey)
                ?: throw IllegalArgumentException("Relay key is not valid base64url")
            require(NotificationSeal.isValidPublicPoint(point)) { "Relay key is not a valid P-256 point" }
            require(keyIdOf(point) == issued.relayKeyId) { "Relay key id does not match relay public key" }
            return PushRelayCredential(
                credential = issued.credential,
                environment = environment,
                expiresS = issued.expiresS,
                relayKeyId = issued.relayKeyId,
                relayKey = issued.relayKey,
                platform = platform,
            )
        }

        fun keyIdOf(pointSec1: ByteArray): String {
            val digest = MessageDigest.getInstance("SHA-256").digest(pointSec1)
            return digest.take(4).joinToString("") { "%02x".format(it) }
        }

        fun newHandleId(): String {
            val bytes = ByteArray(16)
            rng.nextBytes(bytes)
            return bytes.joinToString("") { "%02x".format(it) }
        }
    }
}

/**
 * Decrypted alert payload sealed by `sheprd-remote-control` (`crates/sheprd-remote-control/src/apns/alert.rs`)
 * or by this phone via [SelfTestPush].
 */
@Serializable
data class SealedAlert(
    val v: Int = 1,
    val kind: String = "other",
    val clear: Boolean = false,
    val computer: String,
    val pane: String,
    val title: String = "",
    val subtitle: String = "",
    val body: String = "",
    val badge: Int? = null,
    val permission: Permission? = null,
    val wizz: Boolean = false,
    val test: String? = null,
    val event: String? = null,
    val pr: String? = null,
) {
    @Serializable
    data class Permission(
        val id: Long,
        val options: List<PermissionOption> = emptyList(),
    )

    val parsedKind: Kind
        get() = when (kind) {
            "question" -> Kind.QUESTION
            "turn_ended" -> Kind.TURN_ENDED
            "terminal_asking" -> Kind.TERMINAL_ASKING
            "terminal_done" -> Kind.TERMINAL_DONE
            "error" -> Kind.ERROR
            "test" -> Kind.TEST
            else -> Kind.OTHER
        }

    val pullRequest: AlertPullRequest?
        get() = if (parsedKind == Kind.TURN_ENDED) pr?.let { AlertPullRequest.parse(it) } else null

    enum class Kind {
        QUESTION,
        TURN_ENDED,
        TERMINAL_ASKING,
        TERMINAL_DONE,
        ERROR,
        TEST,
        OTHER;

        val isTerminal: Boolean get() = this == TERMINAL_ASKING || this == TERMINAL_DONE
    }

    companion object {
        fun open(
            sealedBase64Url: String,
            devicePublicSec1: ByteArray,
            agree: (ephemeralPublicSec1: ByteArray) -> ByteArray,
        ): SealedAlert {
            val bytes = Base64Url.decode(sealedBase64Url)
                ?: throw NotificationSeal.SealException("Invalid base64url sealed alert")
            val plaintext = NotificationSeal.open(bytes, devicePublicSec1, NotificationSeal.INFO, agree)
            return SheprdJson.decodeFromString(serializer(), plaintext.decodeToString())
        }

        fun openWithPrivateKey(sealedBase64Url: String, privateScalar32: ByteArray): SealedAlert {
            val bytes = Base64Url.decode(sealedBase64Url)
                ?: throw NotificationSeal.SealException("Invalid base64url sealed alert")
            val plaintext = NotificationSeal.openWithPrivateKey(bytes, privateScalar32, NotificationSeal.INFO)
            return SheprdJson.decodeFromString(serializer(), plaintext.decodeToString())
        }
    }
}

/** Validated GitHub pull request URL attached to a finished turn alert. */
data class AlertPullRequest(
    val owner: String,
    val repo: String,
    val number: Int,
    val url: String,
) {
    companion object {
        private val regex = Regex("""^https://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)/pull/([1-9][0-9]*)$""")

        fun parse(raw: String): AlertPullRequest? {
            val match = regex.matchEntire(raw) ?: return null
            val number = match.groupValues[3].toIntOrNull() ?: return null
            return AlertPullRequest(
                owner = match.groupValues[1],
                repo = match.groupValues[2],
                number = number,
                url = raw,
            )
        }
    }
}

/**
 * Self-test push sealed to the phone's own notify key (`sender = "this-phone"`)
 * and sent directly to `POST /v1/push` so users can verify Push Relay + FCM delivery
 * even when all paired computers are offline.
 */
object SelfTestPush {
    const val SENDER = "this-phone"
    const val PANE = "test"
    const val TITLE = "Test push"
    const val BODY = "From this Android phone: the push relay reaches this device."
    private const val MAX_ID = 64
    private const val MAX_COLLAPSE_ID = 64

    @Serializable
    data class Request(
        @SerialName("collapse_id") val collapseId: String? = null,
        val handle: String,
        val payload: String,
        val priority: String,
        @SerialName("push_type") val pushType: String,
    )

    data class Opened(
        val id: String,
        val title: String,
        val body: String,
    )

    fun validId(id: String): Boolean =
        id.length in 1..MAX_ID && id.all { it == '-' || it in '0'..'9' || it in 'A'..'Z' || it in 'a'..'z' }

    fun request(
        id: String,
        handle: String,
        devicePublicSec1: ByteArray,
        ephemeral: NotificationSeal.P256KeyPair = NotificationSeal.P256KeyPair.generate(),
        nonce: ByteArray? = null,
    ): Request {
        require(validId(id)) { "Invalid test push id" }
        val plaintext = buildJsonObject {
            put("body", BODY)
            put("clear", false)
            put("computer", SENDER)
            put("event", id)
            put("kind", "test")
            put("pane", PANE)
            put("test", id)
            put("title", TITLE)
            put("v", 1)
        }.toString().encodeToByteArray()

        val sealed = if (nonce != null) {
            NotificationSeal.seal(plaintext, devicePublicSec1, NotificationSeal.INFO, ephemeral, nonce)
        } else {
            NotificationSeal.seal(plaintext, devicePublicSec1, NotificationSeal.INFO, ephemeral)
        }

        val outer = buildJsonObject {
            put("aps", buildJsonObject {
                put("alert", buildJsonObject {
                    put("body", "New activity")
                    put("title", "Sheprd")
                })
                put("interruption-level", "active")
                put("mutable-content", 1)
                put("sound", "default")
                put("thread-id", PANE)
            })
            put("sealed", Base64Url.encode(sealed))
        }.toString()

        return Request(
            collapseId = "test-$id".take(MAX_COLLAPSE_ID),
            handle = handle,
            payload = outer,
            priority = "high",
            pushType = "alert",
        )
    }

    fun open(
        sealedBase64Url: String,
        devicePublicSec1: ByteArray,
        agree: (ephemeralPublicSec1: ByteArray) -> ByteArray,
    ): Opened? {
        val alert = SealedAlert.open(sealedBase64Url, devicePublicSec1, agree)
        val id = alert.test ?: return null
        if (alert.parsedKind != SealedAlert.Kind.TEST ||
            alert.computer != SENDER ||
            alert.pane != PANE ||
            !validId(id) ||
            alert.badge != null ||
            alert.permission != null ||
            alert.wizz ||
            alert.clear
        ) {
            return null
        }
        return Opened(id = id, title = alert.title, body = alert.body)
    }
}

/** Parsed reply from `POST /v1/push` on the push relay. */
sealed class PushRelayOutcome {
    data object Delivered : PushRelayOutcome()
    data object Expired : PushRelayOutcome()
    data object Gone : PushRelayOutcome()
    data object Limited : PushRelayOutcome()
    data object Refused : PushRelayOutcome()
    data object Invalid : PushRelayOutcome()
    data object Unavailable : PushRelayOutcome()
    data class Unknown(val status: Int) : PushRelayOutcome()

    val needsNewCredential: Boolean get() = this == Expired || this == Refused

    val failureMessage: String?
        get() = when (this) {
            Delivered -> null
            Expired -> "Push relay credential expired. Re-attesting on the next try."
            Gone -> "Push token was rejected or revoked. Reopen Sheprd to refresh it."
            Limited -> "Push relay or FCM rate limit reached. Try again in a minute."
            Refused -> "Push relay refused this handle. Re-attesting on the next try."
            Invalid -> "Push relay could not parse the push request."
            Unavailable -> "Push relay or FCM is temporarily unavailable."
            is Unknown -> "Push relay answered HTTP $status."
        }

    companion object {
        fun parse(status: Int, outcome: String?): PushRelayOutcome = when (outcome) {
            "delivered" -> Delivered
            "expired" -> Expired
            "gone" -> Gone
            "limited" -> Limited
            "refused" -> Refused
            "invalid" -> Invalid
            "unavailable" -> Unavailable
            else -> when (status) {
                200 -> Delivered
                401 -> Expired
                410 -> Gone
                429 -> Limited
                403 -> Refused
                400 -> Invalid
                503 -> Unavailable
                else -> Unknown(status)
            }
        }
    }
}

/** Bounded deduplication ring for sealed alert `event` ids. */
class SeenAlerts(private val maxEntries: Int = 128) {
    private val seen = LinkedHashSet<String>()

    /** Records [eventId]. Returns `true` if this event was already seen. */
    @Synchronized
    fun recordAndCheckDuplicate(eventId: String?): Boolean {
        if (eventId.isNullOrBlank()) return false
        if (eventId in seen) return true
        if (seen.size >= maxEntries) {
            val oldest = seen.iterator().next()
            seen.remove(oldest)
        }
        seen.add(eventId)
        return false
    }
}

/** Wire builders for `POST /api/apns` and `POST /api/apns/test` on paired computers. */
object PushApiPayloads {
    fun registerJson(
        alertHandle: String,
        environment: PushRelayEnvironment,
        notifyKeyBase64Url: String,
        genericDetail: Boolean = false,
    ): String {
        val obj = buildJsonObject {
            put("activities", buildJsonArray {})
            if (genericDetail) put("activity_detail", "generic")
            put("alert", buildJsonObject {
                put("environment", environment.wireName)
                put("handle", alertHandle)
            })
            put("notify_key", notifyKeyBase64Url)
        }
        return obj.toString()
    }

    /** Explicit `null` clears handles on the computer when the user turns Push Relay off. */
    fun pushRelayOffJson(): String {
        val map = linkedMapOf<String, JsonElement>(
            "activities" to buildJsonArray {},
            "alert" to JsonNull,
            "push_to_start" to JsonNull,
        )
        return JsonObject(map).toString()
    }

    fun testPushRequestJson(id: String): String =
        buildJsonObject { put("id", JsonPrimitive(id)) }.toString()

    @Serializable
    data class RegisterAnswer(
        val delivery: String? = null,
    )

    @Serializable
    data class TestAnswer(
        val outcome: String,
        val status: Int? = null,
    )
}
