package org.sheprd.model

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class PushRelayFixtureTests {
    private fun fixturesRoot(): File {
        val candidates = listOf(
            File("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures"),
            File("../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures"),
            File("ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures"),
        )
        return candidates.firstOrNull { it.isDirectory }
            ?: error("Could not locate iOS Fixtures directory from ${File(".").absolutePath}")
    }

    private fun readJson(relPath: String): JsonObject =
        Json.parseToJsonElement(File(fixturesRoot(), relPath).readText()).jsonObject

    private fun b64(value: String): ByteArray = Base64Url.decode(value) ?: error("Bad base64url: $value")

    @Test
    fun notificationSealMatchesRustFixtureByteForByte() {
        val fx = readJson("seal.json")
        val devPriv = b64(fx["device_private_key"]!!.jsonPrimitive.content)
        val devPub = b64(fx["device_public_key"]!!.jsonPrimitive.content)
        val ephPriv = b64(fx["ephemeral_private_key"]!!.jsonPrimitive.content)
        val nonce = b64(fx["nonce"]!!.jsonPrimitive.content)
        val plaintext = fx["plaintext"]!!.jsonPrimitive.content.encodeToByteArray()
        val expectedSealed = b64(fx["sealed"]!!.jsonPrimitive.content)

        val devPair = NotificationSeal.P256KeyPair.fromPrivateScalar(devPriv)
        assertArrayEquals(devPub, devPair.publicSec1)

        val ephPair = NotificationSeal.P256KeyPair.fromPrivateScalar(ephPriv)
        val actualSealed = NotificationSeal.seal(
            plaintext = plaintext,
            recipientSec1 = devPub,
            info = NotificationSeal.INFO,
            ephemeral = ephPair,
            nonce = nonce,
        )
        assertArrayEquals(expectedSealed, actualSealed)

        val opened = NotificationSeal.openWithPrivateKey(expectedSealed, devPriv, NotificationSeal.INFO)
        assertArrayEquals(plaintext, opened)
    }

    @Test
    fun pushRelayHandleMatchesRustFixtureByteForByte() {
        val fx = readJson("push_relay/handle.json")
        val issued = PushRelayIssued(
            credential = fx["credential"]!!.jsonPrimitive.content,
            expiresS = 1_800_000_000L,
            relayKeyId = fx["relay_key_id"]!!.jsonPrimitive.content,
            relayKey = fx["relay_key"]!!.jsonPrimitive.content,
        )
        val cred = PushRelayCredential.fromIssued(
            issued = issued,
            environment = PushRelayEnvironment.SANDBOX,
            platform = PushRelayPlatform.APNS,
        )
        val eph = NotificationSeal.P256KeyPair.fromPrivateScalar(
            b64(fx["ephemeral_private_key"]!!.jsonPrimitive.content),
        )
        val nonce = b64(fx["nonce"]!!.jsonPrimitive.content)
        val actualHandle = cred.handle(
            token = fx["token"]!!.jsonPrimitive.content,
            kind = PushRelayKind.ACTIVITY,
            platform = PushRelayPlatform.APNS,
            id = fx["id"]!!.jsonPrimitive.content,
            ephemeral = eph,
            nonce = nonce,
        )
        assertEquals(fx["handle"]!!.jsonPrimitive.content, actualHandle)
    }

    @Test
    fun fcmHandleSealsAndOpensWithPlatformFcm() {
        val relayKey = NotificationSeal.P256KeyPair.generate()
        val keyId = PushRelayCredential.keyIdOf(relayKey.publicSec1)
        val cred = PushRelayCredential.fromIssued(
            PushRelayIssued(
                credential = "dummy-credential",
                expiresS = 2_000_000_000L,
                relayKeyId = keyId,
                relayKey = relayKey.publicBase64Url,
            ),
            environment = PushRelayEnvironment.PRODUCTION,
            platform = PushRelayPlatform.FCM,
        )
        val fcmToken = "dGhpcy1pcy1hLXJlYWwtZmNtLXRva2Vu:APA91bHun4MxP5egoKMwt2KZFBaFUH-1RYqx"
        val handle = cred.handle(token = fcmToken, kind = PushRelayKind.ALERT)
        val parts = handle.split('.')
        assertEquals(2, parts.size)
        assertEquals(keyId, parts[0])

        val openedJson = NotificationSeal.openWithPrivateKey(
            b64(parts[1]),
            relayKey.privateScalar,
            NotificationSeal.HANDLE_INFO,
        ).decodeToString()
        val obj = Json.parseToJsonElement(openedJson).jsonObject
        assertEquals("fcm", obj["platform"]!!.jsonPrimitive.content)
        assertEquals("alert", obj["kind"]!!.jsonPrimitive.content)
        assertEquals(fcmToken, obj["token"]!!.jsonPrimitive.content)
        assertEquals("dummy-credential", obj["credential"]!!.jsonPrimitive.content)
    }

    @Test
    fun sealedAlertOpensAllDaemonFixtures() {
        for (name in listOf("notify/alert.json", "notify/finished-pr.json", "notify/test.json")) {
            val fx = readJson(name)
            val devPriv = b64(fx["device_private_key"]!!.jsonPrimitive.content)
            val sealed = fx["apns"]!!.jsonObject["sealed"]!!.jsonPrimitive.content
            val expected = fx["plaintext"]!!.jsonObject

            val alert = SealedAlert.openWithPrivateKey(sealed, devPriv)
            assertEquals(name, expected["kind"]!!.jsonPrimitive.content, alert.kind)
            assertEquals(name, expected["computer"]!!.jsonPrimitive.content, alert.computer)
            assertEquals(name, expected["pane"]!!.jsonPrimitive.content, alert.pane)
            assertEquals(name, expected["title"]!!.jsonPrimitive.content, alert.title)
            assertEquals(name, expected["body"]!!.jsonPrimitive.content, alert.body)
            assertEquals(name, expected["clear"]!!.jsonPrimitive.boolean, alert.clear)
            assertEquals(name, expected["badge"]!!.jsonPrimitive.int, alert.badge)

            if (name == "notify/alert.json") {
                assertEquals(SealedAlert.Kind.QUESTION, alert.parsedKind)
                assertNotNull(alert.permission)
                assertEquals(7L, alert.permission!!.id)
                // The seal carries every option; the notification shows the first four.
                assertEquals(
                    expected["permission"]!!.jsonObject["options"]!!.jsonArray.size,
                    alert.permission!!.options.size,
                )
            }
            if (name == "notify/finished-pr.json") {
                assertEquals(SealedAlert.Kind.TURN_ENDED, alert.parsedKind)
                val pr = alert.pullRequest
                assertNotNull(pr)
                assertEquals(1642, pr!!.number)
            }
            if (name == "notify/test.json") {
                assertEquals(SealedAlert.Kind.TEST, alert.parsedKind)
                assertEquals("6F1D2C3B-0A4E-4F5D-9C8B-7A6E5D4C3B2A", alert.test)
            }
        }
    }

    @Test
    fun selfTestPushRoundTripsAndRejectsComputerAlerts() {
        val ownKey = NotificationSeal.P256KeyPair.generate()
        val testId = "6F1D2C3B-0A4E-4F5D-9C8B-7A6E5D4C3B2A"
        val req = SelfTestPush.request(
            id = testId,
            handle = "77e8e22a.fakehandle",
            devicePublicSec1 = ownKey.publicSec1,
        )
        assertEquals("high", req.priority)
        assertEquals("alert", req.pushType)
        assertEquals("test-$testId", req.collapseId)

        val outer = Json.parseToJsonElement(req.payload).jsonObject
        val sealed = outer["sealed"]!!.jsonPrimitive.content
        val opened = SelfTestPush.open(sealed, ownKey.publicSec1) { eph -> ownKey.agree(eph) }
        assertNotNull(opened)
        assertEquals(testId, opened!!.id)
        assertEquals(SelfTestPush.TITLE, opened.title)

        // A real computer alert sealed to the own key must NOT pass SelfTestPush.open
        val computerAlert = """{"v":1,"kind":"question","clear":false,"computer":"9E92","pane":"w1","title":"Hi","body":"B","badge":1}"""
        val spoofed = Base64Url.encode(
            NotificationSeal.seal(computerAlert.encodeToByteArray(), ownKey.publicSec1, NotificationSeal.INFO),
        )
        assertNull(SelfTestPush.open(spoofed, ownKey.publicSec1) { eph -> ownKey.agree(eph) })
    }

    @Test
    fun seenAlertsDeduplicatesAndPushOffSerializesNulls() {
        val seen = SeenAlerts(maxEntries = 2)
        assertFalse(seen.recordAndCheckDuplicate("e1"))
        assertTrue(seen.recordAndCheckDuplicate("e1"))
        assertFalse(seen.recordAndCheckDuplicate("e2"))
        assertFalse(seen.recordAndCheckDuplicate("e3"))
        // e1 evicted after ring capacity 2
        assertFalse(seen.recordAndCheckDuplicate("e1"))

        val offJson = PushApiPayloads.pushRelayOffJson()
        assertTrue(offJson.contains("\"alert\":null"))
        assertTrue(offJson.contains("\"push_to_start\":null"))
    }
}
