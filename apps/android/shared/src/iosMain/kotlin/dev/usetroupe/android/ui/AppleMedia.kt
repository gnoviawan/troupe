package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import dev.usetroupe.android.platform.ioDispatcher
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okio.FileSystem
import okio.IOException
import okio.Path
import okio.Path.Companion.toPath
import okio.buffer
import okio.use
import platform.Foundation.NSHTTPURLResponse
import platform.Foundation.NSURL
import platform.Foundation.NSURLRequest
import platform.Foundation.NSURLSession
import platform.Foundation.NSURLSessionConfiguration
import platform.Foundation.NSURLSessionTask
import platform.Foundation.NSURLSessionTaskDelegateProtocol
import platform.Foundation.NSUUID
import platform.Foundation.downloadTaskWithRequest
import platform.darwin.NSObject

/** [WebMedia] over `NSURLSession`: the body goes to a file first and is lent from there. Its redirects may not leave https. */
internal class UrlSessionWebMedia : WebMedia {
    private val session = NSURLSession.sessionWithConfiguration(
        NSURLSessionConfiguration.ephemeralSessionConfiguration.apply { timeoutIntervalForRequest = 20.0 },
        delegate = StaysOnHttps(),
        delegateQueue = null,
    )

    override suspend fun <T : Any> read(url: String, use: suspend (MediaSource) -> T?): T? {
        val address = NSURL.URLWithString(url)?.takeIf { it.scheme?.lowercase() == "https" } ?: return null
        val got = suspendCancellableCoroutine<Got?> { fetch(address, it) } ?: return null
        return withContext(ioDispatcher) {
            try {
                FileSystem.SYSTEM.source(got.file).buffer().use { use(MediaSource(got.mime, got.length, it)) }
            } catch (_: IOException) {
                null
            } finally {
                FileSystem.SYSTEM.delete(got.file, mustExist = false)
            }
        }
    }

    private class Got(val file: Path, val mime: String?, val length: Long)

    private fun fetch(address: NSURL, answer: CancellableContinuation<Got?>) {
        val task = session.downloadTaskWithRequest(NSURLRequest.requestWithURL(address)) { at, response, _ ->
            val reply = response as? NSHTTPURLResponse
            val file = at?.path?.takeIf { reply != null && reply.statusCode in 200L..299L }?.toPath()
            // The system takes its file back when this returns.
            val kept = file?.let { FileSystem.SYSTEM_TEMPORARY_DIRECTORY / "web-${NSUUID().UUIDString}" }
            val got = try {
                if (kept != null) FileSystem.SYSTEM.atomicMove(file, kept)
                kept?.let { Got(it, reply?.MIMEType, FileSystem.SYSTEM.metadata(it).size ?: -1) }
            } catch (_: IOException) {
                null
            }
            answer.resume(got) { _, unread, _ -> unread?.let { FileSystem.SYSTEM.delete(it.file, mustExist = false) } }
        }
        answer.invokeOnCancellation { task.cancel() }
        task.resume()
    }
}

/** Not an object: Kotlin/Native 2.5.0 cannot link one that is an Objective-C class. */
private class StaysOnHttps : NSObject(), NSURLSessionTaskDelegateProtocol {
    override fun URLSession(
        session: NSURLSession,
        task: NSURLSessionTask,
        willPerformHTTPRedirection: NSHTTPURLResponse,
        newRequest: NSURLRequest,
        completionHandler: (NSURLRequest?) -> Unit,
    ) = completionHandler(newRequest.takeIf { it.URL?.scheme?.lowercase() == "https" })
}

/** The iPhone app does not look into videos yet: a tile has no picture and no length. */
internal object NoVideoReader : VideoReader {
    override suspend fun ofFile(path: Path): VideoInfo? = null

    override suspend fun ofBytes(bytes: ByteArray): VideoInfo? = null

    override suspend fun ofAddress(url: String): VideoInfo? = null
}
