package org.sheprd.remote.system

import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import org.sheprd.remote.R
import org.sheprd.remote.SheprdApp

/**
 * Optional Foreground Service keeping live socket alerts and ongoing Live Progress notifications
 * active in the background when the user enables Background Live Sync in Settings.
 */
class LiveSyncService : Service() {
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val app = SheprdApp.from(this)
        val notif = SheprdNotifications.buildLiveNotification(this, app.fleet.state.value, app.fleet.settings.value)
            ?: NotificationCompat.Builder(this, SheprdNotifications.CHANNEL_LIVE)
                .setSmallIcon(R.drawable.ic_sheprd_tile)
                .setContentTitle("Sheprd connected")
                .setContentText("Watching your paired computers for questions and progress.")
                .setOngoing(true)
                .build()
        startForeground(SERVICE_NOTIFICATION_ID, notif)
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val SERVICE_NOTIFICATION_ID = 4150

        fun setRunning(context: Context, enabled: Boolean) {
            val intent = Intent(context, LiveSyncService::class.java)
            if (enabled) ContextCompat.startForegroundService(context, intent)
            else context.stopService(intent)
        }
    }
}
