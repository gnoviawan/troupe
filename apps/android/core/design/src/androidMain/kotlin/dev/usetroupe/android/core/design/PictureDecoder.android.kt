package dev.usetroupe.android.core.design

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.IntSize
import java.util.Base64

internal actual val mostSvgPx = Int.MAX_VALUE

internal actual fun pictureSize(head: ByteArray): IntSize? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(head, 0, head.size, bounds)
    return if (bounds.outWidth > 0 && bounds.outHeight > 0) IntSize(bounds.outWidth, bounds.outHeight) else null
}

/** At the smallest power-of-two sample size that still covers [maxPx] on the long edge. */
actual fun decodeSampledImage(bytes: ByteArray, maxPx: Int): ImageBitmap? {
    val size = pictureSize(bytes) ?: return null
    var sample = 1
    while (maxOf(size.width, size.height) / (sample * 2) >= maxPx) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
}

/** BitmapFactory makes every kind small while it reads it. */
actual fun isTooLargeToUnpack(bytes: ByteArray): Boolean = false

internal actual fun decodeMimeBase64(text: String): ByteArray? = try {
    Base64.getMimeDecoder().decode(text)
} catch (_: IllegalArgumentException) {
    null
}
