package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import kotlin.math.abs
import kotlin.math.roundToInt

/** An SVG that was read and can be drawn at any size. */
internal expect class Svg {
    /** Width over height, or something below zero when it does not say. */
    val ratio: Float

    /** The whole of it in [width] by [height] pixels. Null when it cannot be drawn, or with [inTime] not soon. */
    fun draw(width: Int, height: Int, inTime: Boolean = true): ImageBitmap?
}

/** @param bundled a file of the app itself, which needs no caution */
internal expect fun readSvg(svg: String, bundled: Boolean = false): Svg?

/** Only shapes and style, and no work without an end. */
internal expect fun isHarmless(svg: String): Boolean

internal val NOT_SHAPES = setOf("image", "foreignObject", "script")

/**
 * An untrusted SVG drawn into a square of [px], its `currentColor` in [tint]. Null when it carries
 * anything but shapes ([sanitizeAgentSvg]) or cannot be drawn.
 */
fun drawSvg(svg: String, px: Int, tint: Color): ImageBitmap? = sanitizeAgentSvg(svg)?.let { render(it.withColours(tint), px) }

/**
 * An SVG file as a browser shows it in a picture: with its style sheet, the part for the [dark] or the
 * light theme too, and `currentColor` in black. Null when it carries more than shapes and style, asks
 * for too much work, or cannot be drawn. Nothing is fetched and nothing runs.
 */
internal fun drawSvgFile(svg: String, px: Int, dark: Boolean): ImageBitmap? {
    if (svg.length > MAX_SVG_CHARS) return null
    val themed = THEME_QUERY.replace(svg) { query -> if ((query.groupValues[1].lowercase() == "dark") == dark) "@media all " else "@media print " }
    val whole = themed.withColours(Color.Black)
    // Without what stands before it: a declaration can name an encoding, in which another text would be read.
    val start = whole.indexOf("<svg")
    if (start < 0) return null
    // Nothing may change the text from here on, or another one is drawn than was looked at.
    val drawn = whole.substring(start)
    return if (runCatching { isHarmless(drawn) }.getOrDefault(false)) render(drawn, px) else null
}

/** What draws an SVG knows no query for the theme and skips both parts. It draws for `all`, never for `print`. */
private val THEME_QUERY = Regex("""@media[^{@]*prefers-color-scheme\s*:\s*(dark|light)[^{]*""", RegexOption.IGNORE_CASE)

private fun render(svg: String, px: Int): ImageBitmap? = readSvg(svg)?.draw(px, px)

/** `color(display-p3 0.8 0.8 0.8)`: neither phone draws such a colour, and a shape that names one stays empty. */
private val WIDE_COLOUR = Regex("""color\(\s*(?:display-p3|srgb)\s+([\d.]+)(%?)\s+([\d.]+)(%?)\s+([\d.]+)(%?)[^()]*\)""", RegexOption.IGNORE_CASE)

private fun String.withColours(tint: Color): String = replace(Regex(CURRENT_COLOR, RegexOption.IGNORE_CASE), hex(tint)).replace(WIDE_COLOUR) { found ->
    found.groupValues.drop(1).chunked(2).joinToString("", prefix = "#") { (number, percent) ->
        val part = (number.toFloatOrNull() ?: 0f) / if (percent.isEmpty()) 1f else 100f
        (part.coerceIn(0f, 1f) * 255).roundToInt().toString(16).uppercase().padStart(2, '0')
    }
}

/** Whether a person sees anything of this picture on [ground]: one part in a hundred that stands out from it is enough. */
internal fun ImageBitmap.isSeenOn(ground: Color): Boolean {
    val pixels = IntArray(width * height)
    readPixels(pixels)
    val seen = pixels.count { pixel ->
        val color = Color(pixel)
        val apart = maxOf(abs(color.red - ground.red), abs(color.green - ground.green), abs(color.blue - ground.blue))
        apart * color.alpha > STANDS_OUT
    }
    return seen * 100 >= pixels.size
}

/** Black on the tile of the dark theme is 0.12 apart, and nobody sees it. */
private const val STANDS_OUT = 0.15f
