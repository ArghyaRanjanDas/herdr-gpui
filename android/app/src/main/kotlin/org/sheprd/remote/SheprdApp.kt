package org.sheprd.remote

import android.app.Application
import org.sheprd.remote.data.AppRepository
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.system.SheprdNotifications

/**
 * Application entry point owning the singleton [AppRepository] and [FleetController]
 * so Activities, Glance widgets, Quick Settings tiles, Share targets, and notification
 * receivers share one live connection pool and cached state.
 */
class SheprdApp : Application() {
    lateinit var repository: AppRepository
        private set
    lateinit var fleet: FleetController
        private set

    override fun onCreate() {
        super.onCreate()
        SheprdNotifications.createChannels(this)
        repository = AppRepository(this)
        fleet = FleetController(this, repository)
    }

    companion object {
        fun from(context: android.content.Context): SheprdApp =
            context.applicationContext as SheprdApp
    }
}
