package org.sheprd.remote.system

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.appwidget.updateAll
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import org.sheprd.model.ChatLink
import org.sheprd.remote.MainActivity
import org.sheprd.remote.SheprdApp

/**
 * Material You Jetpack Glance home screen widget ("Needs You"):
 * displays waiting questions and running agents with one-tap deep links directly into each chat.
 */
class NeedsYouWidget : GlanceAppWidget() {
    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = SheprdApp.from(context)
        val state = app.fleet.state.value
        val locked = app.fleet.settings.value.requireBiometricLock
        val waiting = if (locked || state.demoMode) emptyList() else state.chatItems.filter { it.needsYou }
        val working = if (locked || state.demoMode) emptyList() else state.chatItems.filter { it.working }

        provideContent {
            GlanceTheme {
                WidgetContent(
                    context = context,
                    locked = locked,
                    waitingCount = waiting.size,
                    workingCount = working.size,
                    rows = (waiting + working).take(3).map { item ->
                        WidgetRow(
                            title = item.chat.title.ifBlank { item.chat.agent ?: "Chat" },
                            subtitle = "${item.computer.name} · ${if (item.needsYou) "Needs you" else "Working"}",
                            uri = ChatLink(item.computer.fingerprint.hex.take(16), item.computer.name, item.chat.pane).toUriString(),
                        )
                    },
                )
            }
        }
    }

    private data class WidgetRow(val title: String, val subtitle: String, val uri: String)

    @Composable
    private fun WidgetContent(
        context: Context,
        locked: Boolean,
        waitingCount: Int,
        workingCount: Int,
        rows: List<WidgetRow>,
    ) {
        val openHome = Intent(context, MainActivity::class.java)
        Column(
            modifier = GlanceModifier
                .fillMaxSize()
                .background(GlanceTheme.colors.surface)
                .cornerRadius(24.dp)
                .padding(14.dp)
                .clickable(actionStartActivity(openHome)),
        ) {
            Row(
                modifier = GlanceModifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Sheprd",
                    style = TextStyle(
                        color = GlanceTheme.colors.onSurface,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Bold,
                    ),
                )
                Spacer(modifier = GlanceModifier.defaultWeight())
                val statusLabel = when {
                    locked -> "Locked"
                    waitingCount > 0 -> "$waitingCount waiting"
                    workingCount > 0 -> "$workingCount working"
                    else -> "All clear"
                }
                Text(
                    text = statusLabel,
                    style = TextStyle(
                        color = if (waitingCount > 0) GlanceTheme.colors.error else GlanceTheme.colors.primary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                    ),
                )
            }

            Spacer(modifier = GlanceModifier.height(8.dp))

            if (locked) {
                Text(
                    text = "Unlock Sheprd to view agent details.",
                    style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 13.sp),
                )
            } else if (rows.isEmpty()) {
                Text(
                    text = "No agents waiting on you right now.",
                    style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 13.sp),
                )
            } else {
                rows.forEach { row ->
                    val intent = Intent(context, MainActivity::class.java).apply {
                        action = Intent.ACTION_VIEW
                        data = Uri.parse(row.uri)
                    }
                    Column(
                        modifier = GlanceModifier
                            .fillMaxWidth()
                            .padding(vertical = 4.dp)
                            .clickable(actionStartActivity(intent)),
                    ) {
                        Text(
                            text = row.title,
                            maxLines = 1,
                            style = TextStyle(
                                color = GlanceTheme.colors.onSurface,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Medium,
                            ),
                        )
                        Text(
                            text = row.subtitle,
                            maxLines = 1,
                            style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 11.sp),
                        )
                    }
                }
            }
        }
    }

    companion object {
        suspend fun refresh(context: Context) {
            NeedsYouWidget().updateAll(context)
        }
    }
}

class NeedsYouWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = NeedsYouWidget()
}
