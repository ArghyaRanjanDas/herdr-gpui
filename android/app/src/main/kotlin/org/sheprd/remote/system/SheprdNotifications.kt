package org.sheprd.remote.system

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatLink
import org.sheprd.model.LiveActivityStyle
import org.sheprd.model.PermissionKind
import org.sheprd.model.SealedAlert
import org.sheprd.remote.MainActivity
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.UserSettings

/**
 * Android notification center:
 * - High-priority Question alerts with inline Permission Answer buttons (never `allow_always` from lock screen)
 * - Direct Reply via `RemoteInput` for finished turns
 * - Ongoing Live Progress notifications mirroring iOS Live Activities in all 5 styles
 *   (Private, Minimal, Standard, Complete, Geek)
 */
object SheprdNotifications {
    const val CHANNEL_QUESTIONS = "sheprd_questions"
    const val CHANNEL_LIVE = "sheprd_live_progress"
    const val CHANNEL_TURNS = "sheprd_turns"

    const val KEY_DIRECT_REPLY = "sheprd_reply_text"
    const val EXTRA_DEVICE = "device"
    const val EXTRA_PANE = "pane"
    const val EXTRA_PERMISSION_ID = "permission_id"
    const val EXTRA_OPTION_ID = "option_id"
    const val ACTION_ANSWER = "org.sheprd.remote.ACTION_ANSWER"
    const val ACTION_REPLY = "org.sheprd.remote.ACTION_REPLY"

    private const val LIVE_NOTIFICATION_ID = 4100
    private const val TEST_NOTIFICATION_ID = 4199

    fun createChannels(context: Context) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_QUESTIONS, "Questions & Approvals", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Alerts when an agent asks a question or waits for permission."
                enableVibration(true)
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_LIVE, "Live Agent Progress", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Ongoing progress notification for active agents across your computers."
                setShowBadge(false)
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_TURNS, "Finished Turns", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "Notifications when an agent finishes a turn."
            },
        )
    }

    fun hasPermission(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
        return ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
    }

    fun buildLiveNotification(context: Context, state: FleetUiState, settings: UserSettings): Notification? {
        val focus: ChatItem = state.chatItems.firstOrNull { it.needsYou }
            ?: state.chatItems.firstOrNull { it.working }
            ?: return null

        val style = settings.liveStyle
        val agentName = focus.chat.agent ?: "Agent"
        val title = when (style) {
            LiveActivityStyle.PRIVATE -> "$agentName · ${if (focus.needsYou) "Waiting" else "Working"}"
            LiveActivityStyle.MINIMAL -> focus.chat.title.ifBlank { agentName }
            else -> if (focus.needsYou) "Needs you · ${focus.chat.title}" else focus.chat.title.ifBlank { agentName }
        }
        val body = when (style) {
            LiveActivityStyle.PRIVATE -> "Open Sheprd for details"
            LiveActivityStyle.MINIMAL -> "${focus.computer.name} · ${if (focus.needsYou) "Needs you" else "Working"}"
            LiveActivityStyle.STANDARD -> focus.question?.title ?: focus.chat.summary?.lastText ?: "Working on ${focus.workspace.label}…"
            LiveActivityStyle.COMPLETE -> buildString {
                append("${focus.computer.name} · ${focus.workspace.label}\n")
                append(focus.question?.title ?: focus.chat.summary?.lastText ?: "Running…")
                focus.chat.summary?.usagePercent?.let { append(" · $it% context") }
            }
            LiveActivityStyle.GEEK -> focus.question?.title
                ?: "${focus.workspace.cwd} (${focus.workspace.branch ?: "detached"}) · ${focus.chat.summary?.lastText.orEmpty()}"
        }

        val openIntent = Intent(context, MainActivity::class.java).apply {
            action = Intent.ACTION_VIEW
            data = Uri.parse(ChatLink(focus.computer.fingerprint.hex.take(16), focus.computer.name, focus.chat.pane).toUriString())
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPending = PendingIntent.getActivity(
            context,
            focus.key.hashCode(),
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val builder = NotificationCompat.Builder(
            context,
            if (focus.needsYou) CHANNEL_QUESTIONS else CHANNEL_LIVE,
        )
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(openPending)
            .setOngoing(focus.working)
            .setOnlyAlertOnce(!focus.needsYou)
            .setVisibility(
                if (style == LiveActivityStyle.PRIVATE) NotificationCompat.VISIBILITY_PRIVATE
                else NotificationCompat.VISIBILITY_PUBLIC,
            )

        if (focus.working) {
            val pct = focus.chat.summary?.usagePercent
            builder.setProgress(100, pct ?: 0, pct == null)
        }

        // Inline answer buttons for waiting questions (never `allow_always` from notification)
        val question = focus.question
        if (question != null && style != LiveActivityStyle.PRIVATE) {
            question.options
                .filter { it.kind != PermissionKind.ALLOW_ALWAYS }
                .take(3)
                .forEachIndexed { idx, opt ->
                    val actionIntent = Intent(context, NotificationActionReceiver::class.java).apply {
                        action = ACTION_ANSWER
                        putExtra(EXTRA_DEVICE, focus.computer.device)
                        putExtra(EXTRA_PANE, focus.chat.pane)
                        putExtra(EXTRA_PERMISSION_ID, question.id)
                        putExtra(EXTRA_OPTION_ID, opt.id)
                    }
                    val pi = PendingIntent.getBroadcast(
                        context,
                        (focus.key.hashCode() * 31) + idx,
                        actionIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    builder.addAction(0, opt.name, pi)
                }
        } else if (style != LiveActivityStyle.PRIVATE) {
            // Direct Reply action to send a quick follow-up prompt right from the shade
            val remoteInput = RemoteInput.Builder(KEY_DIRECT_REPLY).setLabel("Reply to $agentName").build()
            val replyIntent = Intent(context, NotificationActionReceiver::class.java).apply {
                action = ACTION_REPLY
                putExtra(EXTRA_DEVICE, focus.computer.device)
                putExtra(EXTRA_PANE, focus.chat.pane)
            }
            val replyPi = PendingIntent.getBroadcast(
                context,
                focus.key.hashCode() + 99,
                replyIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
            )
            val replyAction = NotificationCompat.Action.Builder(0, "Reply", replyPi)
                .addRemoteInput(remoteInput)
                .build()
            builder.addAction(replyAction)
        }

        return builder.build()
    }

    fun syncLiveProgress(context: Context, state: FleetUiState, settings: UserSettings) {
        if (!hasPermission(context) || state.demoMode) return
        val nm = NotificationManagerCompat.from(context)
        val notif = buildLiveNotification(context, state, settings)
        if (notif != null) {
            try {
                nm.notify(LIVE_NOTIFICATION_ID, notif)
            } catch (_: SecurityException) {
            }
        } else {
            nm.cancel(LIVE_NOTIFICATION_ID)
        }
    }

    fun postTestNotification(context: Context, style: LiveActivityStyle) {
        if (!hasPermission(context)) return
        val title = when (style) {
            LiveActivityStyle.PRIVATE -> "Claude · Working"
            LiveActivityStyle.MINIMAL -> "Test Activity · Studio"
            else -> "Test Live Progress (${style.title})"
        }
        val text = when (style) {
            LiveActivityStyle.PRIVATE -> "Open Sheprd for details"
            LiveActivityStyle.GEEK -> "./gradlew :app:assembleDebug — 148 tests passed"
            else -> "Sheprd live notifications are working on this Android device."
        }
        val notif = NotificationCompat.Builder(context, CHANNEL_TURNS)
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(text)
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(TEST_NOTIFICATION_ID, notif)
        } catch (_: SecurityException) {
        }
    }

    /** Shows a decrypted sealed alert arriving via FCM + push relay. */
    fun postSealedAlert(
        context: Context,
        deviceId: String,
        computerName: String,
        computerFingerprintShort: String,
        alert: SealedAlert,
        liveStyle: LiveActivityStyle,
    ) {
        if (!hasPermission(context)) return
        createChannels(context)
        val isPrivate = liveStyle == LiveActivityStyle.PRIVATE
        val kind = alert.parsedKind
        val channel = when {
            kind == SealedAlert.Kind.QUESTION || kind == SealedAlert.Kind.TERMINAL_ASKING || alert.wizz -> CHANNEL_QUESTIONS
            else -> CHANNEL_TURNS
        }
        val title = when {
            isPrivate && kind != SealedAlert.Kind.TEST -> "Sheprd · $computerName"
            alert.title.isNotBlank() -> alert.title
            else -> "Sheprd"
        }
        val body = when {
            isPrivate && kind != SealedAlert.Kind.TEST -> "Open Sheprd for details"
            alert.subtitle.isNotBlank() && alert.body.isNotBlank() -> "${alert.subtitle}\n${alert.body}"
            alert.body.isNotBlank() -> alert.body
            else -> alert.subtitle.ifBlank { "New activity" }
        }

        val openIntent = Intent(context, MainActivity::class.java).apply {
            action = Intent.ACTION_VIEW
            if (kind != SealedAlert.Kind.TEST) {
                data = Uri.parse(ChatLink(computerFingerprintShort, computerName, alert.pane).toUriString())
            }
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val notifId = alertNotificationId(deviceId, alert.pane)
        val openPending = PendingIntent.getActivity(
            context,
            notifId,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val builder = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(openPending)
            .setAutoCancel(true)
            .setVisibility(
                if (isPrivate) NotificationCompat.VISIBILITY_PRIVATE else NotificationCompat.VISIBILITY_PUBLIC,
            )

        if (alert.wizz) {
            builder.setVibrate(longArrayOf(0, 120, 80, 120, 80, 220))
        }

        // Inline permission answers for questions (never allow_always/reject_always from lock screen)
        val perm = alert.permission
        if (!isPrivate && kind == SealedAlert.Kind.QUESTION && perm != null) {
            perm.options
                .filter { it.kind != PermissionKind.ALLOW_ALWAYS && it.kind != PermissionKind.REJECT_ALWAYS }
                .take(3)
                .forEachIndexed { idx, opt ->
                    val actionIntent = Intent(context, NotificationActionReceiver::class.java).apply {
                        action = ACTION_ANSWER
                        putExtra(EXTRA_DEVICE, deviceId)
                        putExtra(EXTRA_PANE, alert.pane)
                        putExtra(EXTRA_PERMISSION_ID, perm.id)
                        putExtra(EXTRA_OPTION_ID, opt.id)
                    }
                    val pi = PendingIntent.getBroadcast(
                        context,
                        (notifId * 31) + idx,
                        actionIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    builder.addAction(0, opt.name, pi)
                }
        } else if (!isPrivate && kind == SealedAlert.Kind.TURN_ENDED) {
            val remoteInput = RemoteInput.Builder(KEY_DIRECT_REPLY).setLabel("Next prompt").build()
            val replyIntent = Intent(context, NotificationActionReceiver::class.java).apply {
                action = ACTION_REPLY
                putExtra(EXTRA_DEVICE, deviceId)
                putExtra(EXTRA_PANE, alert.pane)
            }
            val replyPi = PendingIntent.getBroadcast(
                context,
                notifId + 97,
                replyIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
            )
            builder.addAction(
                NotificationCompat.Action.Builder(0, "Reply", replyPi)
                    .addRemoteInput(remoteInput)
                    .build(),
            )
            alert.pullRequest?.let { pr ->
                val prIntent = Intent(Intent.ACTION_VIEW, Uri.parse(pr.url))
                val prPi = PendingIntent.getActivity(
                    context,
                    notifId + 101,
                    prIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                builder.addAction(0, "Open PR #${pr.number}", prPi)
            }
        }

        try {
            NotificationManagerCompat.from(context).notify(notifId, builder.build())
        } catch (_: SecurityException) {
        }
    }

    /** Shows a received phone self-test push notification. */
    fun postSelfTestReceipt(context: Context, title: String, body: String) {
        if (!hasPermission(context)) return
        createChannels(context)
        val notif = NotificationCompat.Builder(context, CHANNEL_TURNS)
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(TEST_NOTIFICATION_ID, notif)
        } catch (_: SecurityException) {
        }
    }

    /** Clears notifications for a chat when a sealed `clear` push arrives. */
    fun cancelChatAlert(context: Context, deviceId: String, pane: String) {
        NotificationManagerCompat.from(context).cancel(alertNotificationId(deviceId, pane))
    }

    private fun alertNotificationId(deviceId: String, pane: String): Int =
        5000 + ((deviceId.hashCode() * 31 + pane.hashCode()) and 0x7fff)
}
