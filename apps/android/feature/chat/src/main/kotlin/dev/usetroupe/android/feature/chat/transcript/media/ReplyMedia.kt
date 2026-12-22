package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.runtime.Immutable
import java.io.ByteArrayOutputStream
import java.util.Base64
import java.util.Locale

/** What a markdown image destination renders as (`markdownMediaKind`, `chat-markdown-images.ts`). */
enum class ReplyMediaKind { Image, Video, Audio }

/** One `![alt](url)` of a reply, classified by its url. */
@Immutable
data class ReplyMediaItem(val kind: ReplyMediaKind, val url: String, val alt: String)

fun replyMediaItem(url: String, alt: String): ReplyMediaItem = ReplyMediaItem(replyMediaKind(url), url, alt)

private class MediaType(val kind: ReplyMediaKind, val mime: String)

/**
 * The PWA's `MEDIA_TYPES` (`lib/media-kind.ts`) minus pdf, plus audio extensions: the PWA only
 * knows `data:audio/...`, which left an https `.mp3` drawn as a broken image.
 */
private val EXTENSION_TYPES: Map<String, MediaType> = buildMap {
    fun add(kind: ReplyMediaKind, mime: String, vararg extensions: String) = extensions.forEach { put(it, MediaType(kind, mime)) }
    add(ReplyMediaKind.Image, "image/png", "png")
    add(ReplyMediaKind.Image, "image/jpeg", "jpg", "jpeg")
    add(ReplyMediaKind.Image, "image/gif", "gif")
    add(ReplyMediaKind.Image, "image/webp", "webp")
    add(ReplyMediaKind.Image, "image/bmp", "bmp")
    add(ReplyMediaKind.Image, "image/avif", "avif")
    add(ReplyMediaKind.Image, "image/x-icon", "ico")
    add(ReplyMediaKind.Image, "image/svg+xml", "svg")
    add(ReplyMediaKind.Video, "video/mp4", "mp4", "m4v")
    add(ReplyMediaKind.Video, "video/webm", "webm")
    add(ReplyMediaKind.Video, "video/quicktime", "mov")
    add(ReplyMediaKind.Video, "video/ogg", "ogv")
    add(ReplyMediaKind.Audio, "audio/mpeg", "mp3")
    add(ReplyMediaKind.Audio, "audio/mp4", "m4a")
    add(ReplyMediaKind.Audio, "audio/aac", "aac")
    add(ReplyMediaKind.Audio, "audio/wav", "wav")
    add(ReplyMediaKind.Audio, "audio/ogg", "ogg", "oga")
    add(ReplyMediaKind.Audio, "audio/opus", "opus")
    add(ReplyMediaKind.Audio, "audio/flac", "flac")
}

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

/** Image unless the data mime or the path's extension says video or audio. */
fun replyMediaKind(url: String): ReplyMediaKind {
    val data = parseDataUrl(url)
    if (data != null) {
        return when {
            data.mime.startsWith("video/") -> ReplyMediaKind.Video
            data.mime.startsWith("audio/") -> ReplyMediaKind.Audio
            else -> ReplyMediaKind.Image
        }
    }
    return extensionOf(url)?.let { EXTENSION_TYPES[it]?.kind } ?: ReplyMediaKind.Image
}

/** The mime of a data URL, or the one its extension implies; null when neither says. */
fun mediaMime(url: String): String? = parseDataUrl(url)?.mime?.takeIf { it.isNotEmpty() } ?: extensionOf(url)?.let { EXTENSION_TYPES[it]?.mime }

/** The lower-case extension of the url's last path segment, ignoring query and fragment. */
private fun extensionOf(url: String): String? {
    val trimmed = url.trim()
    val afterScheme = if (trimmed.startsWith("https://", ignoreCase = true)) {
        val rest = trimmed.substring("https://".length)
        rest.indexOf('/').let { if (it < 0) "" else rest.substring(it) }
    } else {
        trimmed
    }
    val path = afterScheme.substringBefore('#').substringBefore('?')
    val name = path.substringAfterLast('/').substringAfterLast('\\')
    val dot = name.lastIndexOf('.')
    if (dot <= 0) return null
    return name.substring(dot + 1).lowercase(Locale.ROOT)
}

/**
 * Whether this client can fetch the url at all. A local path has no binary read route on the
 * host for the phone, so it stays the alt chip.
 */
fun isLoadableMediaUrl(url: String): Boolean {
    val trimmed = url.trim()
    return trimmed.startsWith("https://", ignoreCase = true) || trimmed.startsWith("data:", ignoreCase = true)
}

/** What the lightbox pages through: the loadable images and videos, in reply order. */
fun lightboxItems(items: List<ReplyMediaItem>): List<ReplyMediaItem> = items.filter { it.kind != ReplyMediaKind.Audio && isLoadableMediaUrl(it.url) }

/** One visual unit of a reply's media run, in reply order. */
sealed interface MediaSegment {
    /** Consecutive loadable images, drawn as one [ImageGrid]; image `i` opens lightbox index `firstOpenIndex + i`. */
    data class Images(val items: List<ReplyMediaItem>, val firstOpenIndex: Int) : MediaSegment

    data class Video(val item: ReplyMediaItem, val openIndex: Int) : MediaSegment

    data class Audio(val item: ReplyMediaItem) : MediaSegment

    /** A url this client can't fetch: the alt chip. */
    data class Unloadable(val item: ReplyMediaItem) : MediaSegment
}

/** Groups [items] for drawing. Open indices count exactly the items [lightboxItems] keeps. */
fun mediaSegments(items: List<ReplyMediaItem>): List<MediaSegment> {
    val out = ArrayList<MediaSegment>()
    val run = ArrayList<ReplyMediaItem>()
    var runStart = 0
    var open = 0
    fun flush() {
        if (run.isNotEmpty()) out.add(MediaSegment.Images(run.toList(), runStart))
        run.clear()
    }
    for (item in items) {
        if (!isLoadableMediaUrl(item.url)) {
            flush()
            out.add(MediaSegment.Unloadable(item))
            continue
        }
        when (item.kind) {
            ReplyMediaKind.Image -> {
                if (run.isEmpty()) runStart = open
                run.add(item)
                open++
            }
            ReplyMediaKind.Video -> {
                flush()
                out.add(MediaSegment.Video(item, open))
                open++
            }
            ReplyMediaKind.Audio -> {
                flush()
                out.add(MediaSegment.Audio(item))
            }
        }
    }
    flush()
    return out
}

/** How a run of [count] images lays out (v2 E3 `.grid`). */
sealed interface ImageGrid {
    /** One image, full width. */
    data object Single : ImageGrid

    /** Two images side by side. */
    data object SideBySide : ImageGrid

    /** The first image spans both rows on the left (2fr), the next two stack on the right (1fr); [hidden] more show as "+N" on the third. */
    data class Mosaic(val hidden: Int) : ImageGrid
}

fun imageGrid(count: Int): ImageGrid? = when {
    count <= 0 -> null
    count == 1 -> ImageGrid.Single
    count == 2 -> ImageGrid.SideBySide
    else -> ImageGrid.Mosaic(hidden = count - 3)
}

/** Width over height for a lone image: its own ratio, kept between 3:4 and 2:1 so a tall screenshot doesn't fill the screen. */
fun singleImageAspect(width: Int, height: Int): Float {
    if (width <= 0 || height <= 0) return DEFAULT_IMAGE_ASPECT
    return (width.toFloat() / height).coerceIn(0.75f, 2f)
}

/** The lone image's ratio until its pixels arrive. */
const val DEFAULT_IMAGE_ASPECT = 4f / 3f

/** "0:24", "12:05", "1:05:09"; negative reads as 0:00. */
fun formatDuration(ms: Long): String {
    val total = (ms / 1000).coerceAtLeast(0)
    val hours = total / 3600
    val minutes = (total % 3600) / 60
    val seconds = total % 60
    return if (hours > 0) {
        String.format(Locale.ROOT, "%d:%02d:%02d", hours, minutes, seconds)
    } else {
        String.format(Locale.ROOT, "%d:%02d", minutes, seconds)
    }
}

/** The PWA's `formatSize` (`lib/sftp-format.ts`): "512 B", "212.0 KB", "1.5 MB", "2.0 GB". */
fun formatFileSize(bytes: Long): String = when {
    bytes < 1024 -> "$bytes B"
    bytes < 1_048_576 -> String.format(Locale.ROOT, "%.1f KB", bytes / 1024.0)
    bytes < 1_073_741_824 -> String.format(Locale.ROOT, "%.1f MB", bytes / 1_048_576.0)
    else -> String.format(Locale.ROOT, "%.1f GB", bytes / 1_073_741_824.0)
}

/**
 * [count] bar heights in 0.25..1 from [seed], the same every time for the same seed. There is no
 * decoded waveform to draw, so a stable shape per clip stands in for one.
 */
fun waveformLevels(seed: Int, count: Int): FloatArray {
    // The constant has bits above 31 that a sign-extended Int never matches, so the state is never 0.
    var state = seed.toLong() xor 0x5DEECE66DL
    return FloatArray(count.coerceAtLeast(0)) {
        state = state xor (state shl 13)
        state = state xor (state ushr 7)
        state = state xor (state shl 17)
        val unit = ((state ushr 11) and 0xFFFF).toFloat() / 0xFFFF
        0.25f + unit * 0.75f
    }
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
