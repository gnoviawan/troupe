package dev.usetroupe.android.ui

import android.graphics.Bitmap
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import androidx.compose.ui.graphics.asImageBitmap
import dev.usetroupe.android.feature.chat.transcript.media.TILE_IMAGE_PX
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import okio.Path

/** [WebMedia] over OkHttp, with a client of its own because its redirects may not leave https. */
internal object OkHttpWebMedia : WebMedia {
    private val http by lazy {
        OkHttpClient.Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(20, TimeUnit.SECONDS)
            .followSslRedirects(false)
            .build()
    }

    override suspend fun open(url: String): MediaSource? = withContext(Dispatchers.IO) {
        val request = try {
            Request.Builder().url(url).build()
        } catch (_: IllegalArgumentException) {
            return@withContext null
        }
        val response = try {
            http.newCall(request).execute()
        } catch (_: IOException) {
            return@withContext null
        }
        if (!response.isSuccessful) {
            response.close()
            return@withContext null
        }
        val body = response.body
        // Closing the body's source closes the response.
        MediaSource(body.contentType()?.let { "${it.type}/${it.subtype}" }, body.contentLength(), body.source())
    }
}

/** [VideoReader] over [MediaMetadataRetriever]. */
internal object RetrieverVideoReader : VideoReader {
    override suspend fun ofFile(path: Path): VideoInfo? = read { setDataSource(path.toString()) }

    override suspend fun ofBytes(bytes: ByteArray): VideoInfo? = read { setDataSource(BytesDataSource(bytes)) }

    override suspend fun ofAddress(url: String): VideoInfo? = read { setDataSource(url, emptyMap()) }

    private suspend fun read(open: MediaMetadataRetriever.() -> Unit): VideoInfo? = withContext(Dispatchers.IO) {
        val retriever = MediaMetadataRetriever()
        try {
            retriever.open()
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
