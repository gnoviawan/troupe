package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import kotlin.math.roundToInt

/** How far into a file its `<svg` can stand, after a declaration and comments. */
private const val SVG_HEAD_BYTES = 4096

/** A picture file's pixels, at most about [maxPx] on the long edge; an SVG is drawn at [maxPx]. Null when it is no picture. */
fun decodePicture(bytes: ByteArray, maxPx: Int): ImageBitmap? = decodeSampledImage(bytes, maxPx) ?: drawPictureSvg(bytes, maxPx)

/** Width over height from the first bytes of a picture, or null when they do not say. */
fun pictureRatio(head: ByteArray): Float? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(head, 0, head.size, bounds)
    return if (bounds.outWidth > 0 && bounds.outHeight > 0) bounds.outWidth.toFloat() / bounds.outHeight else null
}

/**
 * An SVG file at its own shape. Unlike [drawSvg] it keeps text, styles and pictures inside the file:
 * AndroidSVG runs no script and, without a resolver, opens no other address. Entities are refused,
 * since a few of them can grow into gigabytes.
 */
private fun drawPictureSvg(bytes: ByteArray, maxPx: Int): ImageBitmap? {
    if (!bytes.decodeToString(0, minOf(bytes.size, SVG_HEAD_BYTES)).contains("<svg", ignoreCase = true)) return null
    val text = bytes.decodeToString()
    if (text.contains("<!ENTITY", ignoreCase = true)) return null
    return runCatching {
        val svg = SVG.getFromString(text)
        val ratio = svg.documentAspectRatio.takeIf { it.isFinite() && it > 0f } ?: 1f
        val width = if (ratio >= 1f) maxPx else (maxPx * ratio).roundToInt().coerceAtLeast(1)
        val height = if (ratio >= 1f) (maxPx / ratio).roundToInt().coerceAtLeast(1) else maxPx
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        svg.scalable().renderToCanvas(Canvas(bitmap), RenderOptions().viewPort(0f, 0f, width.toFloat(), height.toFloat()))
        bitmap.asImageBitmap()
    }.getOrNull()
}
