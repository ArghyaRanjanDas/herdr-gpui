package org.sheprd.remote.ui.components

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.ErrorOutline
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.PriorityHigh
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material.icons.filled.WifiOff
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.launch
import org.sheprd.model.AgentMark
import org.sheprd.model.ChatItem
import org.sheprd.model.Home
import org.sheprd.model.LinkOpening
import org.sheprd.model.Permission
import org.sheprd.model.PermissionKind
import org.sheprd.model.PermissionOption
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.system.BiometricGuard
import org.sheprd.remote.ui.theme.SheprdColors
import kotlin.math.abs

/** Opens a web URL either in an Android Custom Tab or the system browser per Settings. */
fun openWebLink(context: Context, url: String, opening: LinkOpening) {
    val uri = runCatching { Uri.parse(url) }.getOrNull() ?: return
    val scheme = uri.scheme?.lowercase()
    if (scheme != "http" && scheme != "https") return
    if (opening == LinkOpening.IN_APP) {
        runCatching {
            CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, uri)
            return
        }
    }
    runCatching {
        context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

/** Brand-colored agent avatar tile with corner status badge (matching iOS `AgentIcon` + `StatusMark`). */
@Composable
fun AgentBadgeIcon(
    agent: String?,
    status: Home.AgentStatus,
    asking: Boolean = false,
    size: Dp = 36.dp,
) {
    val mark = AgentMark.named(agent)
    val tileColor = when (mark) {
        "claude" -> SheprdColors.AgentClaude
        "codex" -> SheprdColors.AgentCodex
        "gemini" -> SheprdColors.AgentGemini
        "copilot" -> SheprdColors.AgentCopilot
        else -> MaterialTheme.colorScheme.secondaryContainer
    }
    val inkColor = if (mark in setOf("claude", "codex", "gemini", "copilot")) Color.White
    else MaterialTheme.colorScheme.onSecondaryContainer

    val shownStatus = if (asking) Home.AgentStatus.BLOCKED else status

    Box(modifier = Modifier.size(size)) {
        Box(
            modifier = Modifier
                .size(size)
                .clip(RoundedCornerShape(size * 0.30f))
                .background(tileColor),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = mark.first().uppercase(),
                color = inkColor,
                fontWeight = FontWeight.Bold,
                fontSize = (size.value * 0.44f).sp,
            )
        }
        if (shownStatus == Home.AgentStatus.BLOCKED || shownStatus == Home.AgentStatus.WORKING || shownStatus == Home.AgentStatus.DONE) {
            val badgeColor = SheprdColors.statusColor(shownStatus)
            Box(
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .offset(x = 3.dp, y = 3.dp)
                    .size(16.dp)
                    .clip(CircleShape)
                    .background(MaterialTheme.colorScheme.surface)
                    .padding(2.dp)
                    .clip(CircleShape)
                    .background(badgeColor),
                contentAlignment = Alignment.Center,
            ) {
                val icon = when (shownStatus) {
                    Home.AgentStatus.BLOCKED -> Icons.Default.PriorityHigh
                    Home.AgentStatus.WORKING -> Icons.Default.MoreHoriz
                    else -> Icons.Default.Check
                }
                Icon(icon, contentDescription = shownStatus.label, tint = Color.White, modifier = Modifier.size(10.dp))
            }
        }
    }
}

/** Synchronized 900ms working orbit arc matching Sheprd desktop and iOS. */
@Composable
fun WorkingOrbit(
    color: Color = SheprdColors.StatusWorking,
    size: Dp = 12.dp,
) {
    val transition = rememberInfiniteTransition(label = "orbit")
    val angle by transition.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart),
        label = "angle",
    )
    Canvas(modifier = Modifier.size(size)) {
        val stroke = Stroke(width = 2.dp.toPx(), cap = StrokeCap.Round)
        drawCircle(color = color.copy(alpha = 0.28f), style = stroke)
        drawArc(color = color, startAngle = -90f + angle, sweepAngle = 90f, useCenter = false, style = stroke)
    }
}

@Composable
fun WorkspaceStatusMark(workspace: Home.Workspace) {
    when {
        workspace.asking || workspace.status == Home.AgentStatus.BLOCKED ->
            Box(Modifier.size(10.dp).clip(CircleShape).background(SheprdColors.StatusBlocked))
        workspace.status == Home.AgentStatus.WORKING ->
            WorkingOrbit(size = 11.dp)
        workspace.status == Home.AgentStatus.DONE ->
            Box(Modifier.size(10.dp).clip(CircleShape).background(SheprdColors.StatusDone))
        workspace.status == Home.AgentStatus.IDLE ->
            Box(Modifier.size(10.dp).border(1.5.dp, SheprdColors.StatusIdle, CircleShape))
        else ->
            Box(Modifier.size(10.dp).border(1.5.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape))
    }
}

@Composable
fun RepositoryAvatar(label: String, size: Dp = 24.dp) {
    Box(
        modifier = Modifier
            .size(size)
            .clip(RoundedCornerShape(size * 0.30f))
            .background(SheprdColors.repoTint(label)),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label.firstOrNull()?.uppercase() ?: "?",
            color = Color.White,
            fontWeight = FontWeight.Bold,
            fontSize = (size.value * 0.52f).sp,
        )
    }
}

@Composable
fun PullRequestPill(pr: Home.PullRequest) {
    val color = SheprdColors.prToneColor(pr.tone)
    Surface(
        color = color.copy(alpha = 0.16f),
        shape = RoundedCornerShape(50),
    ) {
        Text(
            text = "#${pr.number}",
            color = color,
            style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold, fontFamily = FontFamily.Monospace),
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
        )
    }
}

@Composable
fun UnopenedPrPill(commits: Int) {
    val color = SheprdColors.PrWaiting
    Surface(color = color.copy(alpha = 0.16f), shape = RoundedCornerShape(50)) {
        Text(
            text = "+PR ($commits)",
            color = color,
            style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
        )
    }
}

@Composable
fun UncommittedMark() {
    val color = SheprdColors.PrWaiting
    Box(
        modifier = Modifier
            .size(20.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(color.copy(alpha = 0.16f))
            .border(1.dp, color.copy(alpha = 0.55f), RoundedCornerShape(6.dp)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.Default.Edit, contentDescription = "Uncommitted changes", tint = color, modifier = Modifier.size(11.dp))
    }
}

@Composable
fun TagPill(tag: String) {
    val tint = SheprdColors.repoTint(tag)
    Surface(color = tint.copy(alpha = 0.15f), shape = RoundedCornerShape(50)) {
        Text(
            text = tag,
            color = tint,
            style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
            maxLines = 1,
        )
    }
}

@Composable
fun LoadGauge(label: String, percent: Int) {
    val clamped = percent.coerceIn(0, 100)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        LinearProgressIndicator(
            progress = { clamped / 100f },
            modifier = Modifier.width(36.dp).height(5.dp).clip(RoundedCornerShape(50)),
            color = if (clamped >= 80) SheprdColors.PrHeld else MaterialTheme.colorScheme.primary,
            trackColor = MaterialTheme.colorScheme.surfaceVariant,
        )
        Text(
            "$clamped%",
            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
fun MachineStatusBadge(status: MachineLinkState, waiting: Int = 0) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        when (status) {
            MachineLinkState.ONLINE -> {
                if (waiting > 0) {
                    Surface(color = SheprdColors.StatusBlocked, shape = RoundedCornerShape(50)) {
                        Text(
                            text = if (waiting == 1) "1 needs you" else "$waiting need you",
                            color = Color.White,
                            style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                        )
                    }
                }
                Box(Modifier.size(9.dp).clip(CircleShape).background(SheprdColors.StatusIdle))
            }
            MachineLinkState.CONNECTING -> CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp)
            MachineLinkState.OFFLINE -> Icon(Icons.Default.WifiOff, contentDescription = "Offline", tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(16.dp))
            MachineLinkState.REVOKED -> Icon(Icons.Default.ErrorOutline, contentDescription = "Unpaired", tint = SheprdColors.StatusBlocked, modifier = Modifier.size(16.dp))
            MachineLinkState.OUTDATED -> Surface(color = SheprdColors.PrHeld.copy(alpha = 0.18f), shape = RoundedCornerShape(50)) {
                Text("Update", color = SheprdColors.PrHeld, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp))
            }
        }
    }
}

@Composable
fun ContextRing(percent: Int, onClick: () -> Unit) {
    val clamped = percent.coerceIn(0, 100)
    val color = when {
        clamped >= 85 -> SheprdColors.StatusBlocked
        clamped >= 65 -> SheprdColors.StatusWorking
        else -> MaterialTheme.colorScheme.primary
    }
    Box(
        modifier = Modifier.size(34.dp).clip(CircleShape).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.size(28.dp)) {
            val stroke = Stroke(width = 3.dp.toPx(), cap = StrokeCap.Round)
            drawCircle(color = color.copy(alpha = 0.22f), style = stroke)
            drawArc(color = color, startAngle = -90f, sweepAngle = 360f * (clamped / 100f), useCenter = false, style = stroke)
        }
        Text("$clamped", style = MaterialTheme.typography.labelSmall.copy(fontSize = 9.sp, fontWeight = FontWeight.Bold))
    }
}

/** Inline permission card on Home & Chat allowing one-tap approval (with BiometricPrompt for `allow_always`). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AnswerCard(
    item: ChatItem,
    question: Permission,
    activity: FragmentActivity?,
    onOpenChat: () -> Unit,
    onAnswer: suspend (PermissionOption) -> String?,
    onAnswerQuestion: suspend (List<String>) -> String? = { "This question cannot be answered here." },
) {
    val scope = rememberCoroutineScope()
    var sending by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var chosenOptions by remember(question.id) { mutableStateOf<Set<String>>(emptySet()) }
    var customAnswer by remember(question.id) { mutableStateOf("") }

    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.30f)),
        border = BorderStroke(1.dp, SheprdColors.StatusBlocked.copy(alpha = 0.40f)),
    ) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth().clickable(onClick = onOpenChat),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                AgentBadgeIcon(agent = item.chat.agent, status = Home.AgentStatus.BLOCKED, asking = true, size = 32.dp)
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        item.chat.title.ifBlank { item.chat.agent ?: "Agent" },
                        style = MaterialTheme.typography.titleSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        "${item.computer.name} · ${item.workspace.label}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                    )
                }
            }

            val tags = item.workspace.rowLabels(item.chat.labels)
            if (tags.isNotEmpty()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    tags.forEach { TagPill(it) }
                }
            }

            val asked = question.question
            if (asked != null) {
                asked.header?.takeIf { it.isNotBlank() }?.let { hdr ->
                    Text(hdr, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                }
                Text(
                    text = asked.text.ifBlank { question.title },
                    style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                    modifier = Modifier.clickable(onClick = onOpenChat),
                )
                if (asked.options.isNotEmpty()) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        asked.options.forEach { opt ->
                            val selected = opt.label in chosenOptions
                            FilterChip(
                                selected = selected,
                                onClick = {
                                    chosenOptions = if (asked.multiple) {
                                        if (selected) chosenOptions - opt.label else chosenOptions + opt.label
                                    } else {
                                        if (selected) emptySet() else setOf(opt.label)
                                    }
                                },
                                label = {
                                    Column {
                                        Text(opt.label, maxLines = 2)
                                        opt.description?.takeIf { it.isNotBlank() }?.let { desc ->
                                            Text(desc, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2)
                                        }
                                    }
                                },
                            )
                        }
                    }
                }
                OutlinedTextField(
                    value = customAnswer,
                    onValueChange = { customAnswer = it },
                    label = { Text(if (asked.options.isEmpty()) "Your answer" else "Or type your own answer") },
                    singleLine = false,
                    maxLines = 3,
                    modifier = Modifier.fillMaxWidth(),
                )
                val readyAnswers = asked.answers(chosenOptions, customAnswer)
                Button(
                    enabled = !sending && readyAnswers.isNotEmpty(),
                    onClick = {
                        sending = true
                        problem = null
                        scope.launch {
                            problem = onAnswerQuestion(readyAnswers)
                            sending = false
                        }
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = SheprdColors.StatusBlocked),
                ) {
                    Text(if (sending) "Sending…" else "Send Answer")
                }
            } else {
                Text(
                    text = question.title,
                    style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                    modifier = Modifier.clickable(onClick = onOpenChat),
                )

                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    question.options.forEach { opt ->
                        val onClickOpt = {
                            if (!sending) {
                                sending = true
                                problem = null
                                scope.launch {
                                    val needsAuth = opt.kind == PermissionKind.ALLOW_ALWAYS || opt.kind == PermissionKind.REJECT_ALWAYS
                                    val allowed = if (needsAuth) {
                                        if (activity == null) {
                                            problem = "Device authentication is required for permanent approvals."
                                            false
                                        } else {
                                            val unavailable = BiometricGuard.availabilityMessage(activity)
                                            if (unavailable != null) {
                                                problem = unavailable
                                                false
                                            } else {
                                                BiometricGuard.confirm(
                                                    activity = activity,
                                                    title = if (opt.kind == PermissionKind.ALLOW_ALWAYS) "Always allow?" else "Always deny?",
                                                    subtitle = "Confirm to apply \"${opt.name}\" for \"${question.title}\".",
                                                )
                                            }
                                        }
                                    } else true
                                    if (allowed) {
                                        problem = onAnswer(opt)
                                    }
                                    sending = false
                                }
                            }
                        }
                        if (opt.kind == PermissionKind.ALLOW_ONCE) {
                            Button(
                                onClick = onClickOpt,
                                enabled = !sending,
                                colors = ButtonDefaults.buttonColors(containerColor = SheprdColors.StatusBlocked),
                            ) { Text(opt.name, maxLines = 1) }
                        } else {
                            FilledTonalButton(onClick = onClickOpt, enabled = !sending) {
                                Text(opt.name, maxLines = 1)
                            }
                        }
                    }
                }
            }
            if (problem != null) {
                Text(problem!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

fun relativeTimeLabel(timestampMs: Long, nowMs: Long = System.currentTimeMillis()): String {
    if (timestampMs <= 0L) return ""
    val diffSec = abs(nowMs - timestampMs) / 1000L
    return when {
        diffSec < 60 -> "now"
        diffSec < 3600 -> "${diffSec / 60}m"
        diffSec < 86_400 -> "${diffSec / 3600}h"
        else -> "${diffSec / 86_400}d"
    }
}
