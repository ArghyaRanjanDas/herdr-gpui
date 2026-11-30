package org.sheprd.remote.system

import android.app.PendingIntent
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import org.sheprd.remote.MainActivity
import org.sheprd.remote.SheprdApp

/**
 * Android Quick Settings tile ("Talk to Sheprd") — mirrors iOS Control Center / Action Button control.
 * Shows current waiting count as subtitle and launches the Voice Command sheet in one tap.
 */
class TalkTileService : TileService() {
    override fun onStartListening() {
        val tile = qsTile ?: return
        val waiting = SheprdApp.from(this).fleet.state.value.waitingCount
        tile.state = if (waiting > 0) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = if (waiting > 0) "$waiting waiting" else "Voice command"
        }
        tile.updateTile()
    }

    override fun onClick() {
        val intent = Intent(this, MainActivity::class.java).apply {
            action = Intent.ACTION_VIEW
            data = Uri.parse("herdr-remote://voice")
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val pi = PendingIntent.getActivity(
                this,
                4201,
                intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            startActivityAndCollapse(pi)
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}
