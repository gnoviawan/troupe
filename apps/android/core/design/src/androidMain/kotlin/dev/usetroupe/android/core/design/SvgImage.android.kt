package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import android.graphics.Canvas
import android.util.Xml
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import org.xmlpull.v1.XmlPullParser

internal actual class Svg(private val svg: SVG) {
    actual val ratio: Float = svg.documentAspectRatio

    init {
        svg.scalable()
    }

    actual fun draw(width: Int, height: Int, inTime: Boolean): ImageBitmap? = runCatching {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = if (inTime) TimedCanvas(bitmap) else Canvas(bitmap)
        svg.renderToCanvas(canvas, RenderOptions().viewPort(0f, 0f, width.toFloat(), height.toFloat()))
        bitmap.asImageBitmap()
    }.getOrNull()
}

internal actual fun readSvg(svg: String, bundled: Boolean): Svg? = runCatching { Svg(SVG.getFromString(svg)) }.getOrNull()

/** Fills the room it gets. AndroidSVG draws one with a width and a height at that many pixels, in the corner. */
internal fun SVG.scalable(): SVG = apply {
    if (documentViewBox == null && documentWidth > 0f && documentHeight > 0f) setDocumentViewBox(0f, 0f, documentWidth, documentHeight)
    setDocumentWidth("100%")
    setDocumentHeight("100%")
}

/**
 * Only shapes and style, and no work without an end. AndroidSVG tries every way in which a rule can fit
 * an element, and works out the clips of clips again for each use of them, both without a call to the
 * [TimedCanvas]. The work doubles with each level, so there may only be a few. Of 105 icons in real
 * projects none comes near.
 */
internal actual fun isHarmless(svg: String): Boolean {
    if ("<!ENTITY" in svg) return false
    val xml = Xml.newPullParser().apply {
        setFeature(XmlPullParser.FEATURE_PROCESS_NAMESPACES, true)
        setInput(svg.byteInputStream(), null)
    }
    val rules = StringBuilder()
    var styled = false
    var styleDepth = 0
    var deepest = 0
    var clipDepth = 0
    var clips = 0
    while (xml.next() != XmlPullParser.END_DOCUMENT) {
        when (xml.eventType) {
            XmlPullParser.START_TAG -> {
                if (xml.name in NOT_SHAPES) return false
                deepest = maxOf(deepest, xml.depth)
                if (xml.name == "style" && styleDepth == 0) {
                    styled = true
                    styleDepth = xml.depth
                }
                if (xml.name == "clipPath" && clipDepth == 0) clipDepth = xml.depth
                if (clipDepth > 0 || xml.name == "use") clips++
            }
            XmlPullParser.END_TAG -> {
                if (xml.depth == clipDepth) clipDepth = 0
                if (xml.depth == styleDepth) styleDepth = 0
            }
            XmlPullParser.TEXT -> if (styleDepth > 0) rules.append(xml.text)
        }
    }
    return clips <= MAX_CLIPS && (!styled || deepest <= MAX_STYLED_DEPTH && !SLOW_RULE.containsMatchIn(rules))
}

/** Elements within clips, and copies, which can lead from one clip to the next. */
private const val MAX_CLIPS = 16
private const val MAX_STYLED_DEPTH = 12

/** They look at every element beside or above, each time a rule is tried. A backslash can hide one. */
private val SLOW_RULE = Regex("""[+\\]|not\(|-child|-of-type""", RegexOption.IGNORE_CASE)

/** AndroidSVG saves its canvas for each shape, copy and step of a pattern, so a drawing without an end stops there. */
private class TimedCanvas(bitmap: Bitmap) : Canvas(bitmap) {
    private val start = System.nanoTime()

    override fun save(): Int {
        check(System.nanoTime() - start < MOST_NANOS) { "takes too long" }
        return super.save()
    }

    private companion object {
        const val MOST_NANOS = 500_000_000L
    }
}
