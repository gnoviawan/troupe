package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.toArgb
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.terminal.vt.Flags
import dev.usetroupe.android.core.terminal.vt.Style
import dev.usetroupe.android.core.terminal.vt.Color as CellColor

/** How far a bright ANSI colour moves from its base towards the text colour. */
private const val BRIGHT_MIX = 0.25f

/** The six steps of each channel in xterm's 6x6x6 colour cube (indices 16 to 231). */
private val CUBE_STEPS = intArrayOf(0, 95, 135, 175, 215, 255)

/** An xterm palette entry from 16 to 255 as ARGB: the colour cube, then the 24-step grey ramp. */
internal fun xtermArgb(index: Int): Int {
    require(index in 16..255) { "xterm palette index $index is not in 16..255" }
    if (index >= 232) {
        val level = 8 + (index - 232) * 10
        return argb(level, level, level)
    }
    val i = index - 16
    return argb(CUBE_STEPS[i / 36], CUBE_STEPS[(i / 6) % 6], CUBE_STEPS[i % 6])
}

private fun argb(r: Int, g: Int, b: Int): Int = (0xFF shl 24) or (r shl 16) or (g shl 8) or b

/**
 * The cell colours a terminal draws with. ANSI 0 to 15 come from the design system's muted
 * status tones (TABS-BRIEF: never neon); 16 to 255 are xterm's. Built once per theme; resolving a
 * cell allocates nothing.
 */
@Immutable
internal class TerminalPalette(
    /** [CellColor.Default] text. */
    val foreground: Color,
    /** The screen behind the cells: the text colour of an inverse default cell and a block cursor's glyph. */
    val background: Color,
    private val table: IntArray,
) {
    init {
        require(table.size == 256) { "a terminal palette has 256 entries" }
    }

    fun indexed(index: Int): Color = Color(table[index.coerceIn(0, 255)])

    /** The text colour of [style]: inverse swaps in the background, bold lifts ANSI 0-7 to bright, dim halves it. */
    fun fg(style: Style): Color {
        val flags = style.flags
        val inverse = Flags.INVERSE in flags
        val base = if (inverse) {
            resolve(style.bg, background, bold = false)
        } else {
            resolve(style.fg, foreground, bold = Flags.BOLD in flags)
        }
        return if (Flags.DIM in flags) base.copy(alpha = base.alpha * 0.5f) else base
    }

    /** The fill behind [style]'s cell; [Color.Transparent] lets the screen show through. */
    fun bg(style: Style): Color = if (Flags.INVERSE in style.flags) {
        resolve(style.fg, foreground, bold = false)
    } else {
        resolve(style.bg, Color.Transparent, bold = false)
    }

    private fun resolve(color: CellColor, fallback: Color, bold: Boolean): Color = when (color) {
        CellColor.Default -> fallback
        is CellColor.Indexed -> indexed(if (bold && color.index in 0..7) color.index + 8 else color.index)
        is CellColor.Rgb -> Color(red = color.r, green = color.g, blue = color.b)
    }

    companion object {
        /** The palette for the theme in [colors]; [foreground] is the default text (row previews draw it dimmer). */
        fun from(colors: TroupeColors, foreground: Color = colors.foreground): TerminalPalette {
            val black = if (colors.isDark) colors.popoverEdge else colors.foreground
            val white = if (colors.isDark) colors.secondaryForeground else colors.mutedForeground
            val tones = listOf(colors.destructive, colors.success, colors.warning, colors.primary, colors.done, colors.connection)
            val ansi = buildList {
                add(black)
                addAll(tones)
                add(white)
                add(colors.mutedForeground)
                tones.forEach { add(lerp(it, colors.foreground, BRIGHT_MIX)) }
                add(colors.foreground)
            }
            val table = IntArray(256) { i -> if (i < 16) ansi[i].toArgb() else xtermArgb(i) }
            return TerminalPalette(foreground = foreground, background = colors.background, table = table)
        }
    }
}
