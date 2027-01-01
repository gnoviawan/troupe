package dev.usetroupe.android.ui

import androidx.compose.ui.graphics.ImageBitmap
import dev.usetroupe.android.core.design.bitmapOf
import dev.usetroupe.android.core.net.WebFile
import dev.usetroupe.android.core.net.WebRange
import dev.usetroupe.android.core.net.WebRanges
import dev.usetroupe.android.core.net.downloadFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaParts
import dev.usetroupe.android.feature.chat.transcript.media.TILE_IMAGE_PX
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import dev.usetroupe.android.feature.chat.transcript.media.asAsset
import dev.usetroupe.android.feature.chat.transcript.media.assetOf
import dev.usetroupe.android.platform.ioDispatcher
import kotlin.coroutines.resume
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okio.FileSystem
import okio.IOException
import okio.Path
import okio.Path.Companion.toPath
import okio.buffer
import okio.use
import platform.AVFoundation.*
import platform.CoreGraphics.CGSizeMake
import platform.CoreMedia.CMTimeGetSeconds
import platform.CoreMedia.CMTimeMake
import platform.Foundation.NSUUID

/** [WebMedia] over `NSURLSession`: the body goes to a file first, and is lent from there. */
internal class UrlSessionWebMedia : WebMedia {
    override suspend fun <T : Any> read(url: String, most: Long, use: suspend (MediaSource) -> T?): T? {
        if (!url.startsWith("https://", ignoreCase = true)) return null
        val got = downloadFile(url, most) ?: return null
        val file = got.path.toPath()
        // Around the switch of threads: a cancel can come before its block starts.
        return try {
            withContext(ioDispatcher) { FileSystem.SYSTEM.source(file).buffer().use { use(MediaSource(got.mime, got.size, it)) } }
        } catch (_: IOException) {
            null
        } finally {
            FileSystem.SYSTEM.delete(file, mustExist = false)
        }
    }

    override suspend fun open(url: String, whole: Boolean, onLost: () -> Unit): MediaParts? {
        if (!url.startsWith("https://", ignoreCase = true)) return null
        val name = url.substringBefore('#').substringBefore('?').substringAfterLast('/')
        val ranges = WebRanges(url)
        return when (val start = ranges.read(0, FIRST_BYTES)) {
            is WebRange.Part -> WebParts(name, ranges, start, onLost)
            WebRange.OnlyWhole -> if (whole) downloadFile(url, EXPORT_MAX_BYTES)?.let { WebCopy(name, it) } else null
            WebRange.None -> null
            WebRange.NoAnswer -> null.also { onLost() }
        }.also { if (it !is WebParts) ranges.close() }
    }
}

/** Enough for how long most videos are and how they are packed. */
private const val FIRST_BYTES = 128 * 1024
private const val READS = 3

private class WebParts(override val name: String, private val ranges: WebRanges, start: WebRange.Part, private val onLost: () -> Unit) : MediaParts {
    override val size = start.size
    override val mime = start.mime
    private val first = start.bytes

    override suspend fun read(offset: Long, most: Int): ByteArray? {
        if (offset < first.size) return first.copyOfRange(offset.toInt(), minOf(first.size.toLong(), offset + most).toInt())
        repeat(READS) { tries ->
            if (tries > 0) delay(1.seconds)
            val part = ranges.read(offset, most)
            // Another size is another file.
            if (part is WebRange.Part) return part.bytes.takeIf { part.size == size }
            if (part == WebRange.NoAnswer) onLost()
        }
        return null
    }

    override suspend fun close() = ranges.close()
}

/** From a server that knows no parts. */
private class WebCopy(override val name: String, file: WebFile) : MediaParts {
    override val size = file.size
    override val mime = file.mime
    private val path = file.path.toPath()

    override suspend fun read(offset: Long, most: Int): ByteArray? = withContext(ioDispatcher) {
        try {
            FileSystem.SYSTEM.openReadOnly(path).use { open ->
                open.source(offset).buffer().use { it.readByteArray(minOf(most.toLong(), size - offset)) }
            }
        } catch (_: IOException) {
            null
        }
    }

    override suspend fun close() = FileSystem.SYSTEM.delete(path, mustExist = false)
}

/** [VideoReader] over AVFoundation, which reads of an address only what it needs. */
internal class AssetVideoReader(web: WebMedia) : VideoReader {
    private val previews = WebPreviews(web)

    override suspend fun ofFile(path: Path): VideoInfo? = look(assetOf(path.toString()))

    override suspend fun ofBytes(bytes: ByteArray, mime: String): VideoInfo? = withContext(ioDispatcher) {
        val file = FileSystem.SYSTEM_TEMPORARY_DIRECTORY / "look-${NSUUID().UUIDString}"
        try {
            FileSystem.SYSTEM.write(file) { write(bytes) }
            look(assetOf(file.toString(), mime))
        } catch (_: IOException) {
            null
        } finally {
            FileSystem.SYSTEM.delete(file, mustExist = false)
        }
    }

    override suspend fun ofAddress(url: String): VideoInfo? = previews.of(url) { parts -> parts.asAsset { look(it) } }

    private suspend fun look(asset: AVURLAsset): VideoInfo? {
        val length = lengthOf(asset)
        val frame = firstFrame(asset)
        return if (length == null && frame == null) null else VideoInfo(frame, length)
    }

    private suspend fun lengthOf(asset: AVURLAsset): Long? {
        suspendCancellableCoroutine { asset.loadValuesAsynchronouslyForKeys(listOf(LENGTH)) { it.resume(Unit) } }
        if (asset.statusOfValueForKey(LENGTH, error = null) != AVKeyValueStatusLoaded) return null
        return CMTimeGetSeconds(asset.duration).takeIf { it.isFinite() && it > 0 }?.let { (it * 1000).toLong() }
    }

    private suspend fun firstFrame(asset: AVURLAsset): ImageBitmap? {
        val frames = AVAssetImageGenerator.assetImageGeneratorWithAsset(asset)
        frames.appliesPreferredTrackTransform = true
        frames.maximumSize = CGSizeMake(TILE_IMAGE_PX.toDouble(), TILE_IMAGE_PX.toDouble())
        return suspendCancellableCoroutine { answer ->
            answer.invokeOnCancellation { frames.cancelAllCGImageGeneration() }
            frames.generateCGImageAsynchronouslyForTime(CMTimeMake(0, 1)) { image, _, _ -> answer.resume(image?.let(::bitmapOf)) }
        }
    }

    private companion object {
        const val LENGTH = "duration"
    }
}
