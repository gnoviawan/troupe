package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asComposeImageBitmap
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.Canvas
import org.jetbrains.skia.Data
import org.jetbrains.skia.svg.SVGDOM

/** [text] is what [skiaSvg] wrote, so Skia knows all of it and its work has an end. */
internal actual class Svg(text: String, actual val ratio: Float) {
    private val drawing by lazy { SVGDOM(Data.makeFromBytes(text.encodeToByteArray())) }

    actual fun draw(width: Int, height: Int, inTime: Boolean): ImageBitmap? = runCatching {
        val bitmap = Bitmap()
        check(bitmap.allocN32Pixels(width, height)) { "no room for $width by $height" }
        bitmap.erase(0)
        drawing.setContainerSize(width.toFloat(), height.toFloat())
        drawing.render(Canvas(bitmap))
        bitmap.setImmutable().asComposeImageBitmap()
    }.getOrNull()
}

internal actual fun readSvg(svg: String): Svg? {
    val root = readTree(svg) ?: return null
    return try {
        Svg(skiaSvg(root), root.ratio())
    } catch (_: TooMuch) {
        null
    }
}

internal actual fun isHarmless(svg: String): Boolean =
    "<!ENTITY" !in svg && readTree(svg)?.let { root -> root.all().none { it.name in NOT_SHAPES } } == true
