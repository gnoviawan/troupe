package dev.usetroupe.android.feature.chat.transcript.media

import android.graphics.BitmapFactory
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** A video's first frame and length. [durationMs] also answers for audio, which has no frame. */
@Immutable
data class VideoInfo(val poster: ImageBitmap?, val durationMs: Long?)

/**
 * Fetches reply media for the transcript. Implementations never throw: null means "show the
 * placeholder". [image] decodes at most [maxPx] on the long edge.
 */
interface MediaLoader {
    suspend fun image(url: String, maxPx: Int): ImageBitmap?

    suspend fun videoInfo(url: String): VideoInfo?
}

/** Decodes `data:image/...` URLs in process; anything that needs the network stays null. */
object DataUrlMediaLoader : MediaLoader {
    override suspend fun image(url: String, maxPx: Int): ImageBitmap? {
        val data = parseDataUrl(url)?.takeIf { it.mime.startsWith("image/") } ?: return null
        return withContext(Dispatchers.IO) { data.bytes()?.let { decodeSampledImage(it, maxPx) } }
    }

    override suspend fun videoInfo(url: String): VideoInfo? = null
}

val LocalMediaLoader = staticCompositionLocalOf<MediaLoader> { DataUrlMediaLoader }

/** The long edge a transcript tile, a lightbox thumbnail and the video poster ask for. */
const val TILE_IMAGE_PX = 1024

/** The long edge the lightbox asks for, so a 4x zoom stays sharp enough. */
const val FULL_IMAGE_PX = 2048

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

sealed interface MediaImageState {
    data object Loading : MediaImageState

    data class Ready(val bitmap: ImageBitmap) : MediaImageState

    data object Failed : MediaImageState
}

/** Loads [url] through [LocalMediaLoader]; a url this client can't fetch fails at once. */
@Composable
fun rememberMediaImage(url: String, maxPx: Int): MediaImageState {
    val loader = LocalMediaLoader.current
    val state by produceState<MediaImageState>(MediaImageState.Loading, url, maxPx, loader) {
        value = if (isLoadableMediaUrl(url)) {
            loader.image(url, maxPx)?.let { MediaImageState.Ready(it) } ?: MediaImageState.Failed
        } else {
            MediaImageState.Failed
        }
    }
    return state
}

/** The poster and duration of [url], or null while loading and when there are none. */
@Composable
fun rememberVideoInfo(url: String): VideoInfo? {
    val loader = LocalMediaLoader.current
    val info by produceState<VideoInfo?>(null, url, loader) {
        value = if (isLoadableMediaUrl(url)) loader.videoInfo(url) else null
    }
    return info
}
