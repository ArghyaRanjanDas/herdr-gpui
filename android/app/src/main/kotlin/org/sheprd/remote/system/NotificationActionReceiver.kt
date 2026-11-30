package org.sheprd.remote.system

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import org.sheprd.model.ChatCommand
import org.sheprd.model.PaneKey
import org.sheprd.remote.SheprdApp

/**
 * Handles inline permission answer buttons and Direct Reply inputs straight from
 * Android notifications without bringing the app to the foreground.
 */
class NotificationActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val device = intent.getStringExtra(SheprdNotifications.EXTRA_DEVICE) ?: return
        val pane = intent.getStringExtra(SheprdNotifications.EXTRA_PANE) ?: return
        val fleet = SheprdApp.from(context).fleet
        if (fleet.settings.value.requireBiometricLock) return

        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val key = PaneKey(device, pane)
                when (intent.action) {
                    SheprdNotifications.ACTION_ANSWER -> {
                        val permId = intent.getLongExtra(SheprdNotifications.EXTRA_PERMISSION_ID, -1L)
                        val optionId = intent.getStringExtra(SheprdNotifications.EXTRA_OPTION_ID) ?: return@launch
                        if (permId >= 0L) {
                            fleet.sendChatCommand(key, ChatCommand.Answer(permId, optionId))
                        }
                    }

                    SheprdNotifications.ACTION_REPLY -> {
                        val reply = RemoteInput.getResultsFromIntent(intent)
                            ?.getCharSequence(SheprdNotifications.KEY_DIRECT_REPLY)
                            ?.toString()
                            ?.trim()
                        if (!reply.isNullOrEmpty()) {
                            fleet.sendChatCommand(key, ChatCommand.Prompt(reply))
                        }
                    }
                }
            } finally {
                pending.finish()
            }
        }
    }
}
