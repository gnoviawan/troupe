package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import okio.Buffer
import okio.BufferedSource
import okio.IOException
import okio.Path
import okio.Source

/** Fetches what a reply points at on the web. */
fun interface WebMedia {
    /**
     * Opens an https [url]; null for a failed request or an answer that is no success. A redirect may
     * not leave https: the app allows plain http for computers at home, and a reply's url is untrusted.
     */
    suspend fun open(url: String): MediaSource?

    companion object {
        val None = WebMedia { null }
    }
}

/** An open body: its declared mime and length (-1 when unknown). Close it. */
class MediaSource(val mime: String?, val length: Long, val source: BufferedSource) : AutoCloseable {
    override fun close() = source.close()
}

/**
 * Looks into a video, or a sound, without playing it: the first frame, no larger than a tile
 * ([dev.usetroupe.android.feature.chat.transcript.media.TILE_IMAGE_PX]), and how long it is. Null when it says neither.
 */
interface VideoReader {
    suspend fun ofFile(path: Path): VideoInfo?

    suspend fun ofBytes(bytes: ByteArray): VideoInfo?

    /** An https [url]. */
    suspend fun ofAddress(url: String): VideoInfo?

    object None : VideoReader {
        override suspend fun ofFile(path: Path): VideoInfo? = null

        override suspend fun ofBytes(bytes: ByteArray): VideoInfo? = null

        override suspend fun ofAddress(url: String): VideoInfo? = null
    }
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
