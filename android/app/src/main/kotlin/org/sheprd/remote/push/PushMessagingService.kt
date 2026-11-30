package org.sheprd.remote.push

import android.content.Context
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.sheprd.model.SheprdJson
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.system.SheprdNotifications

/**
 * Receives zero-knowledge data-only FCM messages forwarded by `sheprd-push-relay`.
 *
 * Every incoming message carries encrypted bytes (`data["sealed"]` or `data["payload"]`).
 * Decryption happens locally on the device using [NotifyKeyStore]; neither Google nor the
 * push relay can inspect any chat content.
 */
class SheprdFirebaseMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        val app = application as? SheprdApp ?: return
        app.fleet.onFcmTokenRefreshed(token)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val app = application as? SheprdApp ?: return
        PushMessageHandler.handleData(
            context = applicationContext,
            data = message.data,
            coordinator = app.fleet.push,
            pairedComputers = app.repository.loadComputers(),
            liveStyle = app.fleet.settings.value.liveStyle,
        )
    }
}

/**
 * Pure handler for incoming sealed push data maps (also directly testable outside FCM).
 */
object PushMessageHandler {
    fun handleData(
        context: Context,
        data: Map<String, String>,
        coordinator: PushCoordinator,
        pairedComputers: List<org.sheprd.model.Computer>,
        liveStyle: org.sheprd.model.LiveActivityStyle,
    ) {
        val sealed = extractSealed(data) ?: return
        val opened = coordinator.notifyKeys.openSealedAlert(sealed, pairedComputers) ?: return

        when (opened) {
            is NotifyKeyStore.OpenedAlert.SelfTest -> {
                if (coordinator.seenAlerts.recordAndCheckDuplicate(opened.opened.id)) return
                coordinator.recordTestReceipt(opened.opened.id)
                SheprdNotifications.postSelfTestReceipt(
                    context = context,
                    title = opened.opened.title,
                    body = opened.opened.body,
                )
            }

            is NotifyKeyStore.OpenedAlert.ComputerAlert -> {
                val alert = opened.alert
                if (coordinator.seenAlerts.recordAndCheckDuplicate(alert.event)) return
                alert.test?.let { coordinator.recordTestReceipt(it) }
                if (alert.clear) {
                    SheprdNotifications.cancelChatAlert(context, opened.deviceId, alert.pane)
                    return
                }
                val computer = pairedComputers.firstOrNull { it.device == opened.deviceId }
                SheprdNotifications.postSealedAlert(
                    context = context,
                    deviceId = opened.deviceId,
                    computerName = computer?.name ?: "Computer",
                    computerFingerprintShort = computer?.fingerprint?.hex?.take(16) ?: alert.computer.take(16),
                    alert = alert,
                    liveStyle = liveStyle,
                )
            }
        }
    }

    /** Extracts the base64url `sealed` field either directly from `data["sealed"]` or from JSON `data["payload"]`. */
    internal fun extractSealed(data: Map<String, String>): String? {
        data["sealed"]?.takeIf { it.isNotBlank() }?.let { return it }
        val payload = data["payload"]?.takeIf { it.isNotBlank() } ?: return null
        return runCatching {
            SheprdJson.decodeFromString(JsonObject.serializer(), payload)["sealed"]?.jsonPrimitive?.content
        }.getOrNull()
    }
}
