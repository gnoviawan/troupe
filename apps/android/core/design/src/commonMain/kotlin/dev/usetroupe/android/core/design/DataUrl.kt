package dev.usetroupe.android.core.design

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import java.io.ByteArrayOutputStream
import java.util.Base64
import java.util.Locale

/** A `data:` URL's mime type and payload; [payload] is still encoded. */
data class DataUrl(val mime: String, val base64: Boolean, val payload: String) {
    /** The decoded payload, or null when the base64 is broken. */
    fun bytes(): ByteArray? = if (base64) {
        try {
            Base64.getMimeDecoder().decode(payload)
        } catch (_: IllegalArgumentException) {
            null
        }
    } else {
        percentDecode(payload)
    }
}

/** Splits `data:<mime>[;param]*,<payload>` (`DATA_URL_MIME_RE`); null for any other URL. */
fun parseDataUrl(url: String): DataUrl? {
    val trimmed = url.trim()
    if (!trimmed.startsWith("data:", ignoreCase = true)) return null
    val comma = trimmed.indexOf(',')
    if (comma < 0) return null
    val params = trimmed.substring(5, comma).split(';')
    val mime = params.first().trim().lowercase(Locale.ROOT)
    val base64 = params.drop(1).any { it.trim().equals("base64", ignoreCase = true) }
    return DataUrl(mime, base64, trimmed.substring(comma + 1))
}

/**
 * Decodes [bytes] at the smallest power-of-two sample size that still covers [maxPx] on the long
 * edge, so a 4000px photo never lands in memory at full size.
 */
fun decodeSampledImage(bytes: ByteArray, maxPx: Int): ImageBitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    val longEdge = maxOf(bounds.outWidth, bounds.outHeight)
    if (longEdge <= 0) return null
    var sample = 1
    while (longEdge / (sample * 2) >= maxPx) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
}

private fun percentDecode(text: String): ByteArray {
    val out = ByteArrayOutputStream(text.length)
    var i = 0
    while (i < text.length) {
        val c = text[i]
        if (c == '%' && i + 2 <= text.lastIndex) {
            val hex = text.substring(i + 1, i + 3).toIntOrNull(16)
            if (hex != null) {
                out.write(hex)
                i += 3
                continue
            }
        }
        val end = if (c.isHighSurrogate() && i + 1 < text.length) i + 2 else i + 1
        out.write(text.substring(i, end).toByteArray(Charsets.UTF_8))
        i = end
    }
    return out.toByteArray()
}
