package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asComposeImageBitmap
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.Canvas
import org.jetbrains.skia.Data
import org.jetbrains.skia.svg.SVGDOM

/** [text] is what [skiaSvg] wrote, so Skia knows all of it and its work has an end. */
internal actual class Svg(text: String, actual val ratio: Float, private val source: String, private val notes: SvgNotes?) {
    private val drawing by lazy { SVGDOM(Data.makeFromBytes(text.encodeToByteArray())) }

    actual fun draw(width: Int, height: Int, inTime: Boolean): ImageBitmap? = notes.during(source) {
        runCatching {
            val bitmap = Bitmap()
            check(bitmap.allocN32Pixels(width, height)) { "no room for $width by $height" }
            bitmap.erase(0)
            drawing.setContainerSize(width.toFloat(), height.toFloat())
            drawing.render(Canvas(bitmap))
            bitmap.setImmutable().asComposeImageBitmap()
        }.getOrNull()
    }
}

internal actual fun readSvg(svg: String, bundled: Boolean): Svg? {
    if (svg.length > MOST_CHARS) return null
    val notes = if (bundled) null else SvgNotes.ofApp
    return notes.during(svg) {
        try {
            readTree(svg)?.let { root -> Svg(skiaSvg(root), root.ratio(), svg, notes) }
        } catch (_: TooMuch) {
            null
        }
    }
}

private fun <T> SvgNotes?.during(svg: String, work: () -> T?): T? = if (this == null) work() else during(svg, work)

internal actual fun isHarmless(svg: String): Boolean =
    "<!ENTITY" !in svg && readTree(svg)?.let { root -> root.all().none { it.name in NOT_SHAPES } } == true
