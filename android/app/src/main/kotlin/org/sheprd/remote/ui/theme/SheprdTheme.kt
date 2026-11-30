package org.sheprd.remote.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import org.sheprd.model.AppAppearance
import org.sheprd.model.Home

/** Semantic status & brand colors aligned with Sheprd desktop and iOS. */
object SheprdColors {
    val StatusBlocked = Color(0xFFE5484D)
    val StatusWorking = Color(0xFFF5A623)
    val StatusDone = Color(0xFF12A594)
    val StatusIdle = Color(0xFF30A46C)
    val StatusUnknown = Color(0xFF8B949E)

    val PrAttention = Color(0xFFE5484D)
    val PrHeld = Color(0xFFF76B15)
    val PrMerged = Color(0xFF8E4EC6)
    val PrQueued = Color(0xFFAD7F58)
    val PrReady = Color(0xFF30A46C)
    val PrWaiting = Color(0xFFE5A00D)
    val PrOther = Color(0xFF8B949E)

    val TerminalBackground = Color(0xFF0E1116)
    val TerminalSurface = Color(0xFF161B22)
    val TerminalForeground = Color(0xFFE6EDF3)

    val AgentClaude = Color(0xFFD9643A)
    val AgentCodex = Color(0xFF1A1D24)
    val AgentGemini = Color(0xFF3B7CF0)
    val AgentCopilot = Color(0xFF6E40C9)

    val RepoPalette = listOf(
        Color(0xFF2E9E5B),
        Color(0xFFE67E22),
        Color(0xFF2F7CF6),
        Color(0xFF8E4EC6),
        Color(0xFFD6409F),
        Color(0xFF12A594),
        Color(0xFF5B5BD6),
        Color(0xFF9C6644),
    )

    fun statusColor(status: Home.AgentStatus): Color = when (status) {
        Home.AgentStatus.BLOCKED -> StatusBlocked
        Home.AgentStatus.WORKING -> StatusWorking
        Home.AgentStatus.DONE -> StatusDone
        Home.AgentStatus.IDLE -> StatusIdle
        Home.AgentStatus.UNKNOWN -> StatusUnknown
    }

    fun prToneColor(tone: Home.PullRequest.Tone): Color = when (tone) {
        Home.PullRequest.Tone.ATTENTION -> PrAttention
        Home.PullRequest.Tone.HELD -> PrHeld
        Home.PullRequest.Tone.MERGED -> PrMerged
        Home.PullRequest.Tone.QUEUED -> PrQueued
        Home.PullRequest.Tone.READY -> PrReady
        Home.PullRequest.Tone.WAITING -> PrWaiting
        Home.PullRequest.Tone.OTHER -> PrOther
    }

    fun repoTint(label: String): Color {
        val sum = label.fold(0) { acc, ch -> acc + ch.code }
        return RepoPalette[Math.floorMod(sum, RepoPalette.size)]
    }
}

private val BrandDarkScheme = darkColorScheme(
    primary = Color(0xFF8AB4F8),
    onPrimary = Color(0xFF062E6F),
    primaryContainer = Color(0xFF1E3A5F),
    onPrimaryContainer = Color(0xFFD3E3FD),
    secondary = Color(0xFF6DD5C3),
    onSecondary = Color(0xFF003730),
    secondaryContainer = Color(0xFF114B43),
    onSecondaryContainer = Color(0xFFB5F2E6),
    tertiary = Color(0xFFFFB784),
    background = Color(0xFF0F1218),
    surface = Color(0xFF131720),
    surfaceVariant = Color(0xFF1E2430),
    surfaceContainerLow = Color(0xFF171C26),
    surfaceContainer = Color(0xFF1C222E),
    surfaceContainerHigh = Color(0xFF232A38),
)

private val BrandLightScheme = lightColorScheme(
    primary = Color(0xFF1A56DB),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFDAE6FF),
    onPrimaryContainer = Color(0xFF0A245E),
    secondary = Color(0xFF0D7A6B),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFC8F3EA),
    onSecondaryContainer = Color(0xFF00201C),
    tertiary = Color(0xFFC4552D),
    background = Color(0xFFF6F8FC),
    surface = Color(0xFFFDFEFF),
    surfaceVariant = Color(0xFFE7ECF5),
    surfaceContainerLow = Color(0xFFF2F5FB),
    surfaceContainer = Color(0xFFECEFF7),
    surfaceContainerHigh = Color(0xFFE3E8F2),
)

private val ExpressiveShapes = Shapes(
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(12.dp),
    medium = RoundedCornerShape(18.dp),
    large = RoundedCornerShape(24.dp),
    extraLarge = RoundedCornerShape(32.dp),
)

@Composable
fun SheprdTheme(
    appearance: AppAppearance = AppAppearance.SYSTEM,
    dynamicColor: Boolean = true,
    content: @Composable () -> Unit,
) {
    val dark = when (appearance) {
        AppAppearance.SYSTEM -> isSystemInDarkTheme()
        AppAppearance.LIGHT -> false
        AppAppearance.DARK -> true
    }
    val context = LocalContext.current
    val scheme = when {
        dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> BrandDarkScheme
        else -> BrandLightScheme
    }
    MaterialTheme(
        colorScheme = scheme,
        shapes = ExpressiveShapes,
        content = content,
    )
}
