package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import android.graphics.Canvas
import android.util.Xml
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import java.io.StringReader
import kotlin.math.abs
import kotlin.math.roundToInt
import org.xmlpull.v1.XmlPullParser

/**
 * An untrusted SVG drawn into a square of [px], its `currentColor` in [tint]. Null when it carries
 * anything but shapes ([sanitizeAgentSvg]) or cannot be drawn.
 */
fun drawSvg(svg: String, px: Int, tint: Color): ImageBitmap? = sanitizeAgentSvg(svg)?.let { render(it, px, tint) }

/**
 * An SVG file as a browser shows it in a picture: with its style sheet, the part for the [dark] or the
 * light theme too, and `currentColor` in black. Null when it carries more than shapes and style, asks
 * for too much work, or cannot be drawn. AndroidSVG fetches nothing and runs nothing.
 */
internal fun drawSvgFile(svg: String, px: Int, dark: Boolean): ImageBitmap? {
    if (svg.length > MAX_SVG_CHARS || NOT_SHAPES.containsMatchIn(svg) || !runCatching { isCheap(svg) }.getOrDefault(false)) return null
    val themed = THEME_QUERY.replace(svg) { query -> if ((query.groupValues[1].lowercase() == "dark") == dark) "@media all " else "@media print " }
    return render(themed, px, Color.Black)
}

private val NOT_SHAPES = Regex("<\\s*(image|foreignObject|script)\\b|<!ENTITY", RegexOption.IGNORE_CASE)

/** AndroidSVG knows no query for the theme and skips both parts. It draws for `screen`, never for `print`. */
private val THEME_QUERY = Regex("""@media[^{@]*prefers-color-scheme\s*:\s*(dark|light)[^{]*""", RegexOption.IGNORE_CASE)

/**
 * AndroidSVG tries every way in which a rule can fit an element, and works out the clips of clips again
 * for each use of them, both without a call to the [TimedCanvas]. The work doubles with each level, so
 * there may only be a few. Of 105 icons in real projects none comes near.
 */
private fun isCheap(svg: String): Boolean {
    val xml = Xml.newPullParser().apply {
        setFeature(XmlPullParser.FEATURE_PROCESS_NAMESPACES, true)
        setInput(StringReader(svg))
    }
    val text = StringBuilder()
    var styled = false
    var deepest = 0
    var clipDepth = 0
    var clips = 0
    while (xml.next() != XmlPullParser.END_DOCUMENT) {
        when (xml.eventType) {
            XmlPullParser.START_TAG -> {
                deepest = maxOf(deepest, xml.depth)
                if (xml.name == "style") styled = true
                if (xml.name == "clipPath" && clipDepth == 0) clipDepth = xml.depth
                if (clipDepth > 0 || xml.name == "use") clips++
            }
            XmlPullParser.END_TAG -> if (xml.depth == clipDepth) clipDepth = 0
            XmlPullParser.TEXT -> text.append(xml.text)
        }
    }
    return clips <= MAX_CLIPS && (!styled || deepest <= MAX_STYLED_DEPTH && !SLOW_RULE.containsMatchIn(text))
}

/** Elements within clips, and copies, which can lead from one clip to the next. */
private const val MAX_CLIPS = 16
private const val MAX_STYLED_DEPTH = 12

/** They look at every element beside or above, each time a rule is tried. A backslash can hide one. */
private val SLOW_RULE = Regex("""not\(|-child|-of-type|\\""", RegexOption.IGNORE_CASE)

/** AndroidSVG saves its canvas for each shape, copy and step of a pattern, so a drawing without an end stops there. */
private class TimedCanvas(bitmap: Bitmap) : Canvas(bitmap) {
    private val start = System.nanoTime()

    override fun save(): Int {
        check(System.nanoTime() - start < MOST_NANOS) { "takes too long" }
        return super.save()
    }

    private companion object {
        const val MOST_NANOS = 2_000_000_000L
    }
}

private fun render(svg: String, px: Int, tint: Color): ImageBitmap? = runCatching {
    val coloured = svg.replace(Regex(CURRENT_COLOR, RegexOption.IGNORE_CASE), hex(tint)).withPlainColours()
    val bitmap = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
    SVG.getFromString(coloured).scalable().renderToCanvas(TimedCanvas(bitmap), RenderOptions().viewPort(0f, 0f, px.toFloat(), px.toFloat()))
    bitmap.asImageBitmap()
}.getOrNull()

/** `color(display-p3 0.8 0.8 0.8)`: AndroidSVG knows no such colour, and a shape that names one stays empty. */
private val WIDE_COLOUR = Regex("""color\(\s*(?:display-p3|srgb)\s+([\d.]+)(%?)\s+([\d.]+)(%?)\s+([\d.]+)(%?)[^()]*\)""", RegexOption.IGNORE_CASE)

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
