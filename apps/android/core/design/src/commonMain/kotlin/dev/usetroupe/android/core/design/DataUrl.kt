package dev.usetroupe.android.core.design

/** A `data:` URL's mime type and payload; [payload] is still encoded. */
data class DataUrl(val mime: String, val base64: Boolean, val payload: String) {
    /** The decoded payload, or null when the base64 is broken. */
    fun bytes(): ByteArray? = if (base64) decodeMimeBase64(payload) else percentDecode(payload)
}

/** Splits `data:<mime>[;param]*,<payload>` (`DATA_URL_MIME_RE`); null for any other URL. */
fun parseDataUrl(url: String): DataUrl? {
    val trimmed = url.trim()
    if (!trimmed.startsWith("data:", ignoreCase = true)) return null
    val comma = trimmed.indexOf(',')
    if (comma < 0) return null
    val params = trimmed.substring(5, comma).split(';')
    val mime = params.first().trim().lowercase()
    val base64 = params.drop(1).any { it.trim().equals("base64", ignoreCase = true) }
    return DataUrl(mime, base64, trimmed.substring(comma + 1))
}

/** Base64 with whatever stands between its letters left out, or null when it is broken. */
internal expect fun decodeMimeBase64(text: String): ByteArray?

private fun percentDecode(text: String): ByteArray {
    val from = text.encodeToByteArray()
    val out = ByteArray(from.size)
    var written = 0
    var i = 0
    while (i < from.size) {
        val escaped = if (from[i] == '%'.code.toByte() && i + 2 < from.size) from.decodeToString(i + 1, i + 3).toIntOrNull(16) else null
        out[written++] = escaped?.toByte() ?: from[i]
        i += if (escaped != null) 3 else 1
    }
    return out.copyOf(written)
}
