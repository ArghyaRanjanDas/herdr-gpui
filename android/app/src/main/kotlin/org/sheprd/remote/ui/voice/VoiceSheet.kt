package org.sheprd.remote.ui.voice

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.speech.tts.TextToSpeech
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import kotlinx.coroutines.launch
import org.sheprd.model.ChatCommand
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.FleetController
import org.sheprd.voice.VoiceAnswer
import org.sheprd.voice.VoiceIntent
import org.sheprd.voice.VoiceParser
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun VoiceCommandSheet(
    fleet: FleetController,
    onDismiss: () -> Unit,
    onOpenChat: (PaneKey, String) -> Unit,
) {
    val fleetState by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    val catalog = remember(fleetState) { fleetState.voiceCatalog() }
    var spokenText by remember { mutableStateOf("") }
    var listening by remember { mutableStateOf(false) }
    var statusMessage by remember { mutableStateOf<String?>(null) }
    var hasMicPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED,
        )
    }

    val tts = remember {
        var engine: TextToSpeech? = null
        engine = TextToSpeech(context) { status ->
            if (status == TextToSpeech.SUCCESS) engine?.language = Locale.getDefault()
        }
        engine
    }

    val recognizer = remember {
        if (SpeechRecognizer.isRecognitionAvailable(context)) SpeechRecognizer.createSpeechRecognizer(context) else null
    }

    DisposableEffect(Unit) {
        onDispose {
            recognizer?.destroy()
            tts.shutdown()
        }
    }

    fun startListening() {
        val rec = recognizer ?: run {
            statusMessage = "On-device speech recognizer unavailable — type or use keyboard dictation below."
            return
        }
        rec.setRecognitionListener(
            object : RecognitionListener {
                override fun onReadyForSpeech(params: Bundle?) { listening = true; statusMessage = "Listening…" }
                override fun onBeginningOfSpeech() {}
                override fun onRmsChanged(rmsdB: Float) {}
                override fun onBufferReceived(buffer: ByteArray?) {}
                override fun onEndOfSpeech() { listening = false }
                override fun onError(error: Int) { listening = false; statusMessage = "Stopped listening (code $error)" }
                override fun onPartialResults(partialResults: Bundle?) {
                    partialResults?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.let { spokenText = it }
                }
                override fun onResults(results: Bundle?) {
                    listening = false
                    results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.let { spokenText = it }
                    statusMessage = null
                }
                override fun onEvent(eventType: Int, params: Bundle?) {}
            },
        )
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            if (!settings.voicePhoneLanguage) putExtra(RecognizerIntent.EXTRA_LANGUAGE, "en-US")
        }
        rec.startListening(intent)
    }

    val micLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        hasMicPermission = ok
        if (ok) startListening()
    }

    val draft = remember(spokenText, catalog) { VoiceParser.parse(spokenText, catalog) }
    val plan = remember(draft, catalog) { VoiceParser.plan(draft, catalog) }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Default.GraphicEq, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Text("Talk to Sheprd", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
            }

            OutlinedTextField(
                value = spokenText,
                onValueChange = { spokenText = it },
                label = { Text("Speak or dictate a command") },
                placeholder = { Text("e.g. \"what needs me\", \"allow it\", \"new worktree on studio and ask Claude to fix tests\"") },
                modifier = Modifier.fillMaxWidth(),
                minLines = 2,
                maxLines = 4,
            )

            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                FilledTonalButton(
                    onClick = {
                        if (listening) {
                            recognizer?.stopListening()
                            listening = false
                        } else if (hasMicPermission) {
                            startListening()
                        } else {
                            micLauncher.launch(Manifest.permission.RECORD_AUDIO)
                        }
                    },
                ) {
                    Icon(if (listening) Icons.Default.Stop else Icons.Default.Mic, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(if (listening) "Stop" else "Listen")
                }
                if (statusMessage != null) {
                    Text(statusMessage!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.align(Alignment.CenterVertically))
                }
            }

            if (spokenText.isNotBlank()) {
                Card(
                    modifier = Modifier.fillMaxWidth(),
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.55f)),
                ) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(plan.headline, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
                        Text(plan.summary, style = MaterialTheme.typography.bodySmall)
                        if (plan.intent != VoiceIntent.NONE) {
                            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                                TextButton(onClick = onDismiss) { Text("Cancel") }
                                Button(onClick = {
                                    if (settings.voiceSpeaks) {
                                        tts.speak(plan.summary, TextToSpeech.QUEUE_FLUSH, null, "sheprd-voice")
                                    }
                                    scope.launch {
                                        when (plan.intent) {
                                            VoiceIntent.NEEDS_ME -> statusMessage = plan.summary
                                            VoiceIntent.OPEN_CHAT -> {
                                                val key = plan.draft.chat ?: return@launch
                                                val title = catalog.chats.firstOrNull { it.key == key }?.title ?: "Chat"
                                                onOpenChat(key, title)
                                                onDismiss()
                                            }
                                            VoiceIntent.STOP_CHAT -> {
                                                val key = plan.draft.chat ?: return@launch
                                                fleet.sendChatCommand(key, ChatCommand.Cancel)
                                                onDismiss()
                                            }
                                            VoiceIntent.ANSWER_CHAT -> {
                                                val key = plan.draft.chat ?: return@launch
                                                val item = fleetState.chatItems.firstOrNull { it.key == key }
                                                val q = item?.question ?: return@launch
                                                val opt = when (plan.draft.answer) {
                                                    VoiceAnswer.Allow -> q.allowOption
                                                    VoiceAnswer.Deny -> q.options.firstOrNull { !it.kind.allows }
                                                    else -> null
                                                }
                                                if (opt != null) fleet.sendChatCommand(key, ChatCommand.Answer(q.id, opt.id))
                                                onDismiss()
                                            }
                                            VoiceIntent.ASK_CHAT -> {
                                                val key = plan.draft.chat ?: return@launch
                                                val text = plan.draft.task
                                                if (!text.isNullOrBlank()) fleet.sendChatCommand(key, ChatCommand.Prompt(text))
                                                onOpenChat(key, catalog.chats.firstOrNull { it.key == key }?.title ?: "Chat")
                                                onDismiss()
                                            }
                                            VoiceIntent.NEW_WORKSPACE -> {
                                                val dev = plan.draft.device ?: return@launch
                                                val folder = plan.draft.repo ?: catalog.repositories.firstOrNull { it.device == dev }?.cwd ?: return@launch
                                                fleet.createWorkspace(
                                                    dev,
                                                    NewWorkspaceRequest(
                                                        cwd = folder,
                                                        branch = NewWorkspaceRequest.proposedBranch(),
                                                        agent = plan.draft.agent ?: "claude",
                                                        prompt = plan.draft.task.orEmpty(),
                                                    ),
                                                ).onSuccess { pane -> if (pane != null) onOpenChat(pane, plan.draft.agent ?: "Chat") }
                                                onDismiss()
                                            }
                                            VoiceIntent.NONE -> {}
                                        }
                                    }
                                }) {
                                    Icon(Icons.Default.PlayArrow, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(if (plan.needsConfirmation) "Start" else "Go")
                                }
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}
