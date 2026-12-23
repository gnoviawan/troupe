package dev.usetroupe.android.ui

import android.graphics.Bitmap
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import dev.usetroupe.android.feature.chat.transcript.media.DataUrlMediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.MediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.TILE_IMAGE_PX
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import dev.usetroupe.android.feature.chat.transcript.media.decodeSampledImage
import dev.usetroupe.android.feature.chat.transcript.media.parseDataUrl
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.TimeUnit

/** A reply image bigger than this is not worth a phone's memory; it stays the alt chip. */
private const val IMAGE_MAX_BYTES = 20L * 1024 * 1024

private const val IMAGE_CACHE_BYTES = 32 * 1024 * 1024
private const val VIDEO_CACHE_ENTRIES = 32

/**
 * The one client for reply media, shared by the loader and by save and share. Redirects may not
 * leave https: the app permits cleartext for LAN hosts, and a reply's url is untrusted.
 */
internal val replyMediaHttp: OkHttpClient by lazy {
    OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .followSslRedirects(false)
        .build()
}

/**
 * The app's [MediaLoader]: https images through OkHttp, `data:` images in process, video posters
 * and durations (audio durations too) through [MediaMetadataRetriever]. Decodes are kept in a
 * memory LRU keyed by url and size; failures are not cached, so a later attempt retries.
 */
class ReplyMediaLoader(private val http: OkHttpClient = replyMediaHttp) : MediaLoader {
    private data class Key(val url: String, val maxPx: Int)

    private val images = object : LruCache<Key, ImageBitmap>(IMAGE_CACHE_BYTES) {
        override fun sizeOf(key: Key, value: ImageBitmap): Int = value.asAndroidBitmap().byteCount
    }
    private val videos = LruCache<String, VideoInfo>(VIDEO_CACHE_ENTRIES)

    override suspend fun image(url: String, maxPx: Int): ImageBitmap? {
        val key = Key(url, maxPx)
        images.get(key)?.let { return it }
        val bitmap = if (parseDataUrl(url) != null) {
            DataUrlMediaLoader.image(url, maxPx)
        } else {
            withContext(Dispatchers.IO) { fetchImage(url, maxPx) }
        }
        if (bitmap != null) images.put(key, bitmap)
        return bitmap
    }

    private fun fetchImage(url: String, maxPx: Int): ImageBitmap? = openMediaSource(http, url)?.use { source ->
        if (source.length > IMAGE_MAX_BYTES) return null
        readCapped(source.stream, IMAGE_MAX_BYTES)?.let { decodeSampledImage(it, maxPx) }
    }

    override suspend fun videoInfo(url: String): VideoInfo? {
        videos.get(url)?.let { return it }
        val info = withContext(Dispatchers.IO) { retrieve(url) } ?: return null
        videos.put(url, info)
        return info
    }

    private fun retrieve(url: String): VideoInfo? {
        val data = parseDataUrl(url)
        val trimmed = url.trim()
        if (data == null && !trimmed.startsWith("https://", ignoreCase = true)) return null
        val retriever = MediaMetadataRetriever()
        return try {
            if (data != null) {
                retriever.setDataSource(BytesDataSource(data.bytes() ?: return null))
            } else {
                retriever.setDataSource(trimmed, emptyMap())
            }
            val duration = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
            val frame = retriever.getFrameAtTime(0)?.let(::scaleToTile)?.asImageBitmap()
            if (duration == null && frame == null) null else VideoInfo(frame, duration)
        } catch (_: RuntimeException) {
            null
        } finally {
            runCatching { retriever.release() }
        }
    }

    private fun scaleToTile(frame: Bitmap): Bitmap {
        val longEdge = maxOf(frame.width, frame.height)
        if (longEdge <= TILE_IMAGE_PX) return frame
        val ratio = TILE_IMAGE_PX.toFloat() / longEdge
        val scaled = Bitmap.createScaledBitmap(frame, (frame.width * ratio).toInt().coerceAtLeast(1), (frame.height * ratio).toInt().coerceAtLeast(1), true)
        if (scaled !== frame) frame.recycle()
        return scaled
    }
}

/** A `data:` payload for [MediaMetadataRetriever], which can't read a data URL itself. */
private class BytesDataSource(private val bytes: ByteArray) : MediaDataSource() {
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= bytes.size) return -1
        val count = minOf(size.toLong(), bytes.size - position).toInt()
        System.arraycopy(bytes, position.toInt(), buffer, offset, count)
        return count
    }

    override fun getSize(): Long = bytes.size.toLong()

    override fun close() = Unit
}

/** An open reply media body: its declared mime and length (-1 when unknown). Close it. */
internal class MediaSource(val mime: String?, val length: Long, val stream: InputStream, private val response: Response?) : Closeable {
    override fun close() {
        stream.close()
        response?.close()
    }
}

/**
 * Opens a `data:` or https url; null for any other url, a failed request or a non-2xx answer.
 * Blocking: call it on [Dispatchers.IO].
 */
internal fun openMediaSource(http: OkHttpClient, url: String): MediaSource? {
    val data = parseDataUrl(url)
    if (data != null) {
        val bytes = data.bytes() ?: return null
        return MediaSource(data.mime.ifEmpty { null }, bytes.size.toLong(), ByteArrayInputStream(bytes), null)
    }
    val trimmed = url.trim()
    if (!trimmed.startsWith("https://", ignoreCase = true)) return null
    val request = try {
        Request.Builder().url(trimmed).build()
    } catch (_: IllegalArgumentException) {
        return null
    }
    val response = try {
        http.newCall(request).execute()
    } catch (_: IOException) {
        return null
    }
    if (!response.isSuccessful) {
        response.close()
        return null
    }
    val body = response.body
    val mime = body.contentType()?.let { "${it.type}/${it.subtype}" }
    return MediaSource(mime, body.contentLength(), body.byteStream(), response)
}

/** Reads [input] whole, or null once it passes [cap] bytes. */
internal fun readCapped(input: InputStream, cap: Long): ByteArray? {
    val out = ByteArrayOutputStream()
    return if (copyCapped(input, out, cap)) out.toByteArray() else null
}

/** Copies [input] into [out]; false once it passes [cap] bytes or the read fails. */
internal fun copyCapped(input: InputStream, out: OutputStream, cap: Long): Boolean {
    val buffer = ByteArray(64 * 1024)
    var total = 0L
    return try {
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > cap) return false
            out.write(buffer, 0, read)
        }
        true
    } catch (_: IOException) {
        false
    }
}
