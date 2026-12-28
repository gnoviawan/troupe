package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * An untrusted SVG drawn into a square of [px], its `currentColor` in [tint]. Null when it carries
 * anything but shapes ([sanitizeAgentSvg]) or cannot be drawn.
 */
fun drawSvg(svg: String, px: Int, tint: Color): ImageBitmap? = sanitizeAgentSvg(svg)?.let { render(it, px, tint) }

/**
 * An SVG file as a browser shows it in a picture: with its style sheet, the part for the [dark] or the
 * light theme too, and `currentColor` in black. Null when it carries more than shapes and style, or
 * cannot be drawn. AndroidSVG fetches nothing and runs nothing.
 */
internal fun drawSvgFile(svg: String, px: Int, dark: Boolean): ImageBitmap? {
    if (NOT_SHAPES.containsMatchIn(svg)) return null
    val themed = THEME_QUERY.replace(svg) { query -> if ((query.groupValues[1].lowercase() == "dark") == dark) "@media all " else "@media print " }
    return render(themed, px, Color.Black)
}

private val NOT_SHAPES = Regex("<\\s*(image|foreignObject|script)\\b|<!ENTITY", RegexOption.IGNORE_CASE)

/** AndroidSVG knows no query for the theme and skips both parts. It draws for `screen`, never for `print`. */
private val THEME_QUERY = Regex("""@media[^{]*prefers-color-scheme\s*:\s*(dark|light)[^{]*""", RegexOption.IGNORE_CASE)

private fun render(svg: String, px: Int, tint: Color): ImageBitmap? = runCatching {
    val coloured = svg.replace(Regex(CURRENT_COLOR, RegexOption.IGNORE_CASE), hex(tint)).withPlainColours()
    val bitmap = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
    SVG.getFromString(coloured).scalable().renderToCanvas(Canvas(bitmap), RenderOptions().viewPort(0f, 0f, px.toFloat(), px.toFloat()))
    bitmap.asImageBitmap()
}.getOrNull()

/** `color(display-p3 0.8 0.8 0.8)`: AndroidSVG knows no such colour, and a shape that names one stays empty. */
private val WIDE_COLOUR = Regex("""color\(\s*(?:display-p3|srgb)\s+([\d.]+)(%?)\s+([\d.]+)(%?)\s+([\d.]+)(%?)[^)]*\)""", RegexOption.IGNORE_CASE)

private fun String.withPlainColours(): String = replace(WIDE_COLOUR) { found ->
    found.groupValues.drop(1).chunked(2).joinToString("", prefix = "#") { (number, percent) ->
        val part = (number.toFloatOrNull() ?: 0f) / if (percent.isEmpty()) 1f else 100f
        "%02X".format((part.coerceIn(0f, 1f) * 255).roundToInt())
    }
}

/** Whether a person sees anything of this picture on [ground]: one part in a hundred that stands out from it is enough. */
internal fun ImageBitmap.isSeenOn(ground: Color): Boolean {
    val pixels = IntArray(width * height)
    asAndroidBitmap().copy(Bitmap.Config.ARGB_8888, false).getPixels(pixels, 0, width, 0, 0, width, height)
    val seen = pixels.count { pixel ->
        val color = Color(pixel)
        val apart = maxOf(abs(color.red - ground.red), abs(color.green - ground.green), abs(color.blue - ground.blue))
        apart * color.alpha > STANDS_OUT
    }
    return seen * 100 >= pixels.size
}

/** Black on the tile of the dark theme is 0.12 apart, and nobody sees it. */
private const val STANDS_OUT = 0.15f
