package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.unit.IntSize
import kotlin.math.roundToInt

/** How far into a file its `<svg` can stand, after a declaration and comments. */
private const val SVG_HEAD_BYTES = 4096

/** The long edge up to which this phone draws an SVG that someone else wrote. */
internal expect val mostSvgPx: Int

/** The size of a picture from its first bytes, without unpacking it. Null when they do not say. */
internal expect fun pictureSize(head: ByteArray): IntSize?

/** The pixels of a picture file at about [maxPx] on the long edge, so a 4000px photo never lands in memory at full size. */
expect fun decodeSampledImage(bytes: ByteArray, maxPx: Int): ImageBitmap?

/** Whether this phone does not unpack a picture because of its pixels: a small file can name more than the memory holds. */
expect fun isTooLargeToUnpack(bytes: ByteArray): Boolean

/** A picture file's pixels, at most about [maxPx] on the long edge; an SVG is drawn at [maxPx], or [mostSvgPx]. Null when it is no picture. */
fun decodePicture(bytes: ByteArray, maxPx: Int): ImageBitmap? = decodeSampledImage(bytes, maxPx) ?: drawPictureSvg(bytes, minOf(maxPx, mostSvgPx))

/** Width over height from the first bytes of a picture, or null when they do not say. */
fun pictureRatio(head: ByteArray): Float? = pictureSize(head)?.let { it.width.toFloat() / it.height }

/**
 * An SVG file at its own shape. Unlike [drawSvg] it keeps text, styles and pictures inside the file: what
 * draws it runs no script and opens no other address. Entities are refused, since a few of them can grow
 * into gigabytes.
 */
private fun drawPictureSvg(bytes: ByteArray, maxPx: Int): ImageBitmap? {
    if (!bytes.decodeToString(0, minOf(bytes.size, SVG_HEAD_BYTES)).contains("<svg", ignoreCase = true)) return null
    val text = bytes.decodeToString()
    if (text.contains("<!ENTITY", ignoreCase = true)) return null
    val svg = readSvg(text) ?: return null
    val ratio = svg.ratio.takeIf { it.isFinite() && it > 0f } ?: 1f
    val width = if (ratio >= 1f) maxPx else (maxPx * ratio).roundToInt().coerceAtLeast(1)
    val height = if (ratio >= 1f) (maxPx / ratio).roundToInt().coerceAtLeast(1) else maxPx
    return svg.draw(width, height, inTime = false)
}
