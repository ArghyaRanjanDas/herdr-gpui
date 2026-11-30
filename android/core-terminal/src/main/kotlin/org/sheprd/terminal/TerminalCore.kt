package org.sheprd.terminal

import kotlinx.serialization.Serializable
import org.sheprd.model.TermScreen
import org.sheprd.model.TermSize

/**
 * Herdr terminal key syntax, customizable 2-row key bar layout, cell grid metrics,
 * and cell-based terminal selection (matching `ios/SheprdRemoteCore/Sources/SheprdTerminal/`).
 */
@Serializable
data class TermKeySpec(
    val id: String,
    val label: String,
    /** Herdr key token sent to `/api/term/{pane}/keys` (e.g. "Escape", "Tab", "Ctrl+c", "Up"). */
    val key: String,
    val stickyModifier: Boolean = false,
)

@Serializable
data class TermKeysLayout(
    val top: List<TermKeySpec> = defaultTop,
    val bottom: List<TermKeySpec> = defaultBottom,
) {
    companion object {
        val defaultTop = listOf(
            TermKeySpec("esc", "Esc", "Escape"),
            TermKeySpec("tab", "Tab", "Tab"),
            TermKeySpec("ctrl", "Ctrl", "Ctrl", stickyModifier = true),
            TermKeySpec("alt", "Alt", "Alt", stickyModifier = true),
            TermKeySpec("ctrl_c", "^C", "Ctrl+c"),
            TermKeySpec("ctrl_d", "^D", "Ctrl+d"),
            TermKeySpec("ctrl_l", "^L", "Ctrl+l"),
            TermKeySpec("ctrl_z", "^Z", "Ctrl+z"),
        )

        val defaultBottom = listOf(
            TermKeySpec("up", "↑", "Up"),
            TermKeySpec("down", "↓", "Down"),
            TermKeySpec("left", "←", "Left"),
            TermKeySpec("right", "→", "Right"),
            TermKeySpec("home", "Home", "Home"),
            TermKeySpec("end", "End", "End"),
            TermKeySpec("pgup", "PgUp", "PageUp"),
            TermKeySpec("pgdn", "PgDn", "PageDown"),
        )

        val allAvailable = defaultTop + defaultBottom + listOf(
            TermKeySpec("shift_tab", "⇧Tab", "Shift+Tab"),
            TermKeySpec("slash", "/", "/"),
            TermKeySpec("pipe", "|", "|"),
            TermKeySpec("dash", "-", "-"),
            TermKeySpec("tilde", "~", "~"),
            TermKeySpec("enter", "↵", "Enter"),
            TermKeySpec("ctrl_a", "^A", "Ctrl+a"),
            TermKeySpec("ctrl_e", "^E", "Ctrl+e"),
            TermKeySpec("ctrl_r", "^R", "Ctrl+r"),
            TermKeySpec("ctrl_u", "^U", "Ctrl+u"),
            TermKeySpec("ctrl_w", "^W", "Ctrl+w"),
        )
    }
}

/** Translates typed characters and active sticky modifiers into Herdr key tokens. */
object TermKeyEncoder {
    fun encodeChar(c: Char, ctrl: Boolean, alt: Boolean): String {
        val base = when (c) {
            '\n', '\r' -> "Enter"
            '\t' -> "Tab"
            '\u007F', '\b' -> "Backspace"
            '\u001B' -> "Escape"
            ' ' -> "Space"
            else -> c.toString()
        }
        return buildString {
            if (ctrl) append("Ctrl+")
            if (alt) append("Alt+")
            append(base)
        }
    }

    fun applyModifiers(key: String, ctrl: Boolean, alt: Boolean): String {
        if (key.startsWith("Ctrl+") || key.startsWith("Alt+")) return key
        return buildString {
            if (ctrl) append("Ctrl+")
            if (alt) append("Alt+")
            append(key)
        }
    }
}

/** Cell coordinate `(row, col)` and normalized selection range on a [TermScreen]. */
data class TermCell(val row: Int, val col: Int) : Comparable<TermCell> {
    override fun compareTo(other: TermCell): Int =
        if (row != other.row) row.compareTo(other.row) else col.compareTo(other.col)
}

data class TermSelection(val anchor: TermCell, val extent: TermCell) {
    val start: TermCell get() = minOf(anchor, extent)
    val end: TermCell get() = maxOf(anchor, extent)

    fun columnsIn(row: Int, lastCol: Int): IntRange? {
        if (row < start.row || row > end.row || lastCol < 0) return null
        val from = if (row == start.row) start.col.coerceIn(0, lastCol) else 0
        val to = if (row == end.row) end.col.coerceIn(0, lastCol) else lastCol
        return if (from <= to) from..to else null
    }

    fun extractText(screen: TermScreen): String {
        val lines = mutableListOf<String>()
        for (r in start.row..minOf(end.row, screen.rows.lastIndex)) {
            val rowText = screen.rows[r].joinToString("") { if (it.hidden) " ".repeat(it.text.length) else it.text }
            val range = columnsIn(r, (rowText.length - 1).coerceAtLeast(0)) ?: continue
            val slice = if (rowText.isEmpty()) "" else rowText.substring(
                range.first.coerceAtMost(rowText.length),
                (range.last + 1).coerceAtMost(rowText.length),
            )
            lines.add(slice.trimEnd())
        }
        return lines.joinToString("\n")
    }
}

/** Computes responsive terminal grid size from viewport dimensions and monospace cell metrics. */
object TermGeometry {
    fun fitSize(widthPx: Float, heightPx: Float, cellWidthPx: Float, lineHeightPx: Float): TermSize {
        if (widthPx <= 0f || heightPx <= 0f || cellWidthPx <= 0f || lineHeightPx <= 0f) {
            return TermSize(cols = 80, rows = 24)
        }
        val cols = (widthPx / cellWidthPx).toInt().coerceIn(24, 240)
        val rows = (heightPx / lineHeightPx).toInt().coerceIn(8, 120)
        return TermSize(cols = cols, rows = rows)
    }

    fun rowText(runs: List<TermScreen.Run>): String =
        runs.joinToString("") { if (it.hidden) " ".repeat(it.text.length) else it.text }
}
