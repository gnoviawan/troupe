package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.ui.graphics.Color
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.terminal.vt.Flags
import dev.usetroupe.android.core.terminal.vt.Style
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test
import dev.usetroupe.android.core.terminal.vt.Color as CellColor

/** How a cell's colours and attributes resolve against the design system's tokens. */
class TerminalPaletteTest {
    private val colors = TroupeColors.Dark
    private val palette = TerminalPalette.from(colors)

    @Test
    fun theColourCubeAndGreyRampFollowXterm() {
        assertEquals(0xFF000000.toInt(), xtermArgb(16))
        assertEquals(0xFF5F87AF.toInt(), xtermArgb(16 + 36 * 1 + 6 * 2 + 3))
        assertEquals(0xFFFF0000.toInt(), xtermArgb(196))
        assertEquals(0xFFFFFFFF.toInt(), xtermArgb(231))
        assertEquals(0xFF080808.toInt(), xtermArgb(232))
        assertEquals(0xFFEEEEEE.toInt(), xtermArgb(255))
    }

    @Test
    fun ansiColoursAreTheMutedStatusTones() {
        assertEquals(colors.destructive, palette.indexed(1))
        assertEquals(colors.success, palette.indexed(2))
        assertEquals(colors.warning, palette.indexed(3))
        assertEquals(colors.connection, palette.indexed(6))
        assertEquals(colors.mutedForeground, palette.indexed(8))
        assertEquals(colors.foreground, palette.indexed(15))
    }

    @Test
    fun defaultColoursAreTheTextAndTheScreen() {
        assertEquals(colors.foreground, palette.fg(Style.DEFAULT))
        assertEquals(Color.Transparent, palette.bg(Style.DEFAULT))
    }

    @Test
    fun boldLiftsTheFirstEightToBright() {
        val red = Style(fg = CellColor.Indexed(1))
        val boldRed = red.copy(flags = Flags.BOLD)
        assertEquals(palette.indexed(9), palette.fg(boldRed))
        assertNotEquals(palette.fg(red), palette.fg(boldRed))
        assertEquals("bold leaves 256-colour indices alone", palette.indexed(100), palette.fg(Style(fg = CellColor.Indexed(100), flags = Flags.BOLD)))
    }

    @Test
    fun inverseSwapsTextAndFill() {
        val inverse = Style(flags = Flags.INVERSE)
        assertEquals(colors.background, palette.fg(inverse))
        assertEquals(colors.foreground, palette.bg(inverse))
        val green = Style(fg = CellColor.Indexed(2), bg = CellColor.Indexed(4), flags = Flags.INVERSE)
        assertEquals(palette.indexed(4), palette.fg(green))
        assertEquals(palette.indexed(2), palette.bg(green))
    }

    @Test
    fun dimHalvesTheText() {
        assertEquals(0.5f, palette.fg(Style(flags = Flags.DIM)).alpha, 0.01f)
    }

    @Test
    fun truecolourIsUsedAsGiven() {
        assertEquals(Color(red = 12, green = 34, blue = 56), palette.fg(Style(fg = CellColor.Rgb(12, 34, 56))))
        assertEquals(Color(red = 1, green = 2, blue = 3), palette.bg(Style(bg = CellColor.Rgb(1, 2, 3))))
    }

    @Test
    fun aRowPreviewCanDrawDefaultTextDimmer() {
        val preview = TerminalPalette.from(colors, foreground = colors.secondaryForeground)
        assertEquals(colors.secondaryForeground, preview.fg(Style.DEFAULT))
    }
}
