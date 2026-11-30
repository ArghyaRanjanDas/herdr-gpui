package org.sheprd.terminal

import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.model.TermScreen

class TerminalCoreTests {
    @Test
    fun keyEncoderHandlesModifiersAndSpecialKeys() {
        assertEquals("Ctrl+c", TermKeyEncoder.encodeChar('c', ctrl = true, alt = false))
        assertEquals("Alt+Enter", TermKeyEncoder.encodeChar('\n', ctrl = false, alt = true))
        assertEquals("Ctrl+Alt+Space", TermKeyEncoder.encodeChar(' ', ctrl = true, alt = true))
        assertEquals("Ctrl+Up", TermKeyEncoder.applyModifiers("Up", ctrl = true, alt = false))
    }

    @Test
    fun selectionExtractsMultiLineText() {
        val screen = TermScreen(
            pane = "p1",
            columns = 20,
            rows = listOf(
                listOf(TermScreen.Run("hello world")),
                listOf(TermScreen.Run("second line")),
            ),
        )
        val sel = TermSelection(TermCell(0, 6), TermCell(1, 5))
        assertEquals("world\nsecond", sel.extractText(screen))
    }

    @Test
    fun fitSizeClampsToValidGrid() {
        val sz = TermGeometry.fitSize(360f, 640f, 8f, 16f)
        assertEquals(45, sz.cols)
        assertEquals(40, sz.rows)
    }
}
