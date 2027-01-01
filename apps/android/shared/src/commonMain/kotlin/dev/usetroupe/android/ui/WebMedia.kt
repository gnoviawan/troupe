package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.chat.transcript.media.MediaParts
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import okio.Buffer
import okio.BufferedSource
import okio.IOException
import okio.Path
import okio.Source

/** Fetches what a reply points at on the web. */
interface WebMedia {
    /**
     * Lends [use] the body behind an https [url], and closes it afterwards, also when the caller is gone by
     * the time the answer comes. Null for a failed request or an answer that is no success. A redirect may
     * not leave https: the app allows plain http for computers at home, and a reply's url is untrusted.
     * Of a body longer than [most] bytes nobody has a use, so a phone that fetches it first stops there.
     */
    suspend fun <T : Any> read(url: String, most: Long, use: suspend (MediaSource) -> T?): T?

    /**
     * The file behind an https [url] for a player that reads it where it is, on the same terms. Null when it cannot be
     * had. From a server that gives no parts it comes as a [whole], or not at all.
     * [onLost] hears when the connection failed, now or in a later read: that says nothing about the file.
     */
    suspend fun open(url: String, whole: Boolean, onLost: () -> Unit = {}): MediaParts? = null
}

/** A body to read from: its declared mime and length (-1 when unknown). Whoever lends it closes it. */
class MediaSource(val mime: String?, val length: Long, val source: BufferedSource)

/**
 * Looks into a video, or a sound, without playing it: the first frame, no larger than a tile
 * ([dev.usetroupe.android.feature.chat.transcript.media.TILE_IMAGE_PX]), and how long it is. Null when it says neither.
 */
interface VideoReader {
    suspend fun ofFile(path: Path): VideoInfo?

    /** @param mime what the [bytes] are said to be */
    suspend fun ofBytes(bytes: ByteArray, mime: String): VideoInfo?

    /** An https [url]. */
    suspend fun ofAddress(url: String): VideoInfo?
}

/** Reads [source] whole; null once it passes [cap] bytes or fails. [onHead] gets its first bytes when they are there. */
internal fun readCapped(source: Source, cap: Long, onHead: (ByteArray) -> Unit = {}): ByteArray? {
    val read = Buffer()
    var told = false
    return try {
        while (source.read(read, READ_BYTES) >= 0) {
            if (read.size > cap) return null
            if (told || read.size < HEAD_BYTES) continue
            told = true
            onHead(read.copy().readByteArray())
        }
        read.readByteArray()
    } catch (_: IOException) {
        null
    }
}

private const val READ_BYTES = 64L * 1024

/** Enough for the size of nearly every picture, past the notes a camera puts first. */
private const val HEAD_BYTES = 64 * 1024
