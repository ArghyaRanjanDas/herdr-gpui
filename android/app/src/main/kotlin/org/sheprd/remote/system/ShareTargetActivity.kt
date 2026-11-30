package org.sheprd.remote.system

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.launch
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.ui.theme.SheprdTheme

/**
 * Android Share Sheet target (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`) — mirrors iOS `SheprdRemoteShare`.
 * Lets the user send text, URLs, or up to 4 images from any Android app straight into a paired chat,
 * enforcing the same Biometric App Lock and `FLAG_SECURE` screenshot protection as `MainActivity`.
 */
class ShareTargetActivity : FragmentActivity() {
    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val app = SheprdApp.from(this)
        val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
        val imageUris = extractImageUris(intent).take(4)

        setContent {
            val settings by app.fleet.settings.collectAsState()
            val fleetState by app.fleet.state.collectAsState()
            val scope = rememberCoroutineScope()
            var prompt by remember { mutableStateOf(sharedText) }
            var sending by remember { mutableStateOf(false) }
            var error by remember { mutableStateOf<String?>(null) }
            var unlocked by remember(settings.requireBiometricLock) { mutableStateOf(!settings.requireBiometricLock) }
            var lockMessage by remember { mutableStateOf<String?>(null) }
            val lifecycleOwner = LocalLifecycleOwner.current

            LaunchedEffect(settings.requireBiometricLock) {
                if (settings.requireBiometricLock) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                } else {
                    window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                }
            }

            DisposableEffect(lifecycleOwner, settings.requireBiometricLock) {
                val observer = LifecycleEventObserver { _, event ->
                    if (event == Lifecycle.Event.ON_STOP && settings.requireBiometricLock) {
                        unlocked = false
                    }
                }
                lifecycleOwner.lifecycle.addObserver(observer)
                onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
            }

            SheprdTheme(appearance = settings.appearance, dynamicColor = settings.dynamicColor) {
                if (settings.requireBiometricLock && !unlocked) {
                    LaunchedEffect(settings.requireBiometricLock, unlocked) {
                        val unavailable = BiometricGuard.availabilityMessage(this@ShareTargetActivity)
                        if (unavailable != null) {
                            lockMessage = unavailable
                        } else {
                            lockMessage = null
                            unlocked = BiometricGuard.confirm(
                                activity = this@ShareTargetActivity,
                                title = "Unlock Sheprd",
                                subtitle = "Verify your identity before sharing to a chat.",
                            )
                        }
                    }
                    Surface(modifier = Modifier.fillMaxSize()) {
                        Column(
                            modifier = Modifier.fillMaxSize().padding(32.dp),
                            verticalArrangement = Arrangement.Center,
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Icon(Icons.Default.Fingerprint, contentDescription = null, modifier = Modifier.size(64.dp), tint = MaterialTheme.colorScheme.primary)
                            Spacer(Modifier.height(16.dp))
                            Text("Sheprd is locked", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                            lockMessage?.let { msg ->
                                Spacer(Modifier.height(8.dp))
                                Text(msg, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center)
                            }
                            Spacer(Modifier.height(16.dp))
                            Button(onClick = {
                                scope.launch {
                                    val unavailable = BiometricGuard.availabilityMessage(this@ShareTargetActivity)
                                    if (unavailable != null) {
                                        lockMessage = unavailable
                                    } else {
                                        lockMessage = null
                                        unlocked = BiometricGuard.confirm(
                                            activity = this@ShareTargetActivity,
                                            title = "Unlock Sheprd",
                                            subtitle = "Verify your identity before sharing to a chat.",
                                        )
                                    }
                                }
                            }) { Text("Unlock") }
                        }
                    }
                    return@SheprdTheme
                }

                Scaffold(
                    topBar = {
                        TopAppBar(
                            title = { Text("Send to Sheprd") },
                            navigationIcon = {
                                IconButton(onClick = { finish() }) {
                                    Icon(Icons.Default.Close, contentDescription = "Close")
                                }
                            },
                        )
                    },
                ) { padding ->
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(padding)
                            .padding(horizontal = 16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        OutlinedTextField(
                            value = prompt,
                            onValueChange = { prompt = it },
                            label = { Text("Prompt") },
                            modifier = Modifier.fillMaxWidth(),
                            minLines = 2,
                            maxLines = 5,
                        )
                        if (imageUris.isNotEmpty()) {
                            Text(
                                "${imageUris.size} image(s) attached",
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                        if (error != null) {
                            Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                        }
                        Text("Choose a chat", style = MaterialTheme.typography.titleSmall)
                        LazyColumn(modifier = Modifier.weight(1f)) {
                            items(fleetState.chatItems, key = { it.id }) { item ->
                                ListItem(
                                    headlineContent = { Text(item.chat.title.ifBlank { item.chat.agent ?: "Chat" }) },
                                    supportingContent = { Text("${item.computer.name} · ${item.workspace.label}") },
                                    trailingContent = { Icon(Icons.AutoMirrored.Filled.Send, contentDescription = "Send") },
                                    modifier = Modifier.clickable(enabled = !sending) {
                                        if (settings.requireBiometricLock && !unlocked) return@clickable
                                        sending = true
                                        error = null
                                        scope.launch {
                                            val bytes = imageUris.mapNotNull { uri ->
                                                runCatching { contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull()
                                            }
                                            val err = app.fleet.uploadAndPrompt(item.key, prompt.ifBlank { "Shared from Android" }, bytes)
                                            if (err == null) finish()
                                            else {
                                                error = err
                                                sending = false
                                            }
                                        }
                                    },
                                )
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                    }
                }
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun extractImageUris(intent: Intent): List<Uri> = when (intent.action) {
        Intent.ACTION_SEND -> {
            val uri = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                intent.getParcelableExtra(Intent.EXTRA_STREAM)
            }
            listOfNotNull(uri)
        }
        Intent.ACTION_SEND_MULTIPLE -> {
            val list = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
            }
            list.orEmpty()
        }
        else -> emptyList()
    }
}
