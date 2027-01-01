package dev.usetroupe.android.ui

import dev.usetroupe.android.core.net.downloadFile
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import dev.usetroupe.android.platform.ioDispatcher
import kotlinx.coroutines.withContext
import okio.FileSystem
import okio.IOException
import okio.Path
import okio.Path.Companion.toPath
import okio.buffer
import okio.use

/** [WebMedia] over `NSURLSession`: the body goes to a file first, of no more than [most] bytes, and is lent from there. */
internal class UrlSessionWebMedia(private val most: Long = IMAGE_MAX_BYTES) : WebMedia {
    override suspend fun <T : Any> read(url: String, use: suspend (MediaSource) -> T?): T? {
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
}

/** The iPhone app does not look into videos yet: a tile has no picture and no length. */
internal object NoVideoReader : VideoReader {
    override suspend fun ofFile(path: Path): VideoInfo? = null

    override suspend fun ofBytes(bytes: ByteArray): VideoInfo? = null

    override suspend fun ofAddress(url: String): VideoInfo? = null
}
