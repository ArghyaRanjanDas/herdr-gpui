package org.sheprd.remote.system

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.launch
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.ui.theme.SheprdTheme

/**
 * Android Share Sheet target (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`) — mirrors iOS `SheprdRemoteShare`.
 * Lets the user send text, URLs, or up to 4 images from any Android app straight into a paired chat.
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

            SheprdTheme(appearance = settings.appearance, dynamicColor = settings.dynamicColor) {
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
