package org.sheprd.remote

import android.content.Intent
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.fragment.app.FragmentActivity
import org.sheprd.model.ChatLink
import org.sheprd.model.PaneKey
import org.sheprd.remote.ui.PendingDeepLink
import org.sheprd.remote.ui.RootScreen
import org.sheprd.remote.ui.theme.SheprdTheme

class MainActivity : FragmentActivity() {
    private val pendingLink = mutableStateOf<PendingDeepLink?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        handleIntent(intent)

        val app = SheprdApp.from(this)
        setContent {
            val settings by app.fleet.settings.collectAsState()

            // Hide app contents in Android Recents when Biometric App Lock is active.
            LaunchedEffect(settings.requireBiometricLock) {
                if (settings.requireBiometricLock) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                } else {
                    window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                }
            }

            SheprdTheme(
                appearance = settings.appearance,
                dynamicColor = settings.dynamicColor,
            ) {
                RootScreen(
                    fleet = app.fleet,
                    activity = this,
                    deepLink = pendingLink.value,
                    onDeepLinkConsumed = { pendingLink.value = null },
                )
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(intent: Intent?) {
        val data = intent?.data?.toString() ?: return
        val app = SheprdApp.from(this)
        when {
            data.startsWith("herdr-remote://voice") || data.startsWith("sheprd://voice") -> {
                pendingLink.value = PendingDeepLink(openVoice = true)
            }
            data.startsWith("herdr-remote://new-workspace") || data.startsWith("sheprd://new-workspace") -> {
                pendingLink.value = PendingDeepLink(openNewWorkspace = true)
            }
            else -> {
                val chat = ChatLink.parse(data) ?: return
                val fpPrefix = chat.fingerprintPrefix
                val pcName = chat.computer
                val machines = app.fleet.state.value.machines
                val matched = machines.firstOrNull { m ->
                    (fpPrefix != null && m.computer.fingerprint.hex.startsWith(fpPrefix, ignoreCase = true)) ||
                        (pcName != null && m.computer.name.equals(pcName, ignoreCase = true))
                } ?: machines.firstOrNull()
                if (matched != null) {
                    pendingLink.value = PendingDeepLink(openChat = PaneKey(matched.computer.device, chat.pane))
                }
            }
        }
    }
}
