@file:OptIn(ExperimentalForeignApi::class)

package dev.usetroupe.android.core.net

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.suspendCancellableCoroutine
import platform.Foundation.*
import platform.darwin.NSObject

/** What a server answers to the wish for a part of a file. */
sealed interface WebRange {
    /** Of a file of [size] bytes in all. */
    class Part(val bytes: ByteArray, val size: Long, val mime: String?) : WebRange

    /** It has the file, and gives it only as a whole. */
    data object OnlyWhole : WebRange

    data object None : WebRange

    /** The connection failed, so nobody knows. */
    data object NoAnswer : WebRange
}

/** Reads the file behind [url] part by part, over one connection. A redirect may not leave https. */
class WebRanges(private val url: String) {
    private val session = NSURLSession.sessionWithConfiguration(privateSessionConfiguration().apply { timeoutIntervalForRequest = 20.0 })

    /** At most [most] bytes from [offset], fewer only at the end. */
    suspend fun read(offset: Long, most: Int): WebRange {
        val address = NSURL.URLWithString(url) ?: return WebRange.None
        val request = NSMutableURLRequest(uRL = address)
        request.setValue("bytes=$offset-${offset + most - 1}", forHTTPHeaderField = "Range")
        // The numbers count what is sent, so it may not be packed.
        request.setValue("identity", forHTTPHeaderField = "Accept-Encoding")
        return suspendCancellableCoroutine { answer ->
            val task = session.dataTaskWithRequest(request)
            task.delegate = Ranged(offset, most, answer)
            answer.invokeOnCancellation { task.cancel() }
            task.resume()
        }
    }

    fun close() = session.invalidateAndCancel()
}

private class Ranged(private val offset: Long, private val most: Int, private val answer: CancellableContinuation<WebRange>) :
    NSObject(),
    NSURLSessionDataDelegateProtocol {
    private var end: WebRange = WebRange.None
    private var size = 0L
    private var mime: String? = null
    private var bytes: ByteArray? = null
    private var got = 0

    override fun URLSession(
        session: NSURLSession,
        dataTask: NSURLSessionDataTask,
        didReceiveResponse: NSURLResponse,
        completionHandler: (NSURLSessionResponseDisposition) -> Unit,
    ) {
        val reply = didReceiveResponse as? NSHTTPURLResponse
        // An answer of many parts comes here once for each of them.
        if (reply?.statusCode == 206L && bytes == null) {
            open(contentRange(reply.valueForHTTPHeaderField("Content-Range")), reply.MIMEType)
        } else if (reply?.statusCode == 200L) {
            end = WebRange.OnlyWhole
        }
        completionHandler(if (bytes == null) NSURLSessionResponseCancel else NSURLSessionResponseAllow)
    }

    private fun open(range: ContentRange?, kind: String?) {
        if (range == null || range.first != offset || range.last - offset >= most) return
        bytes = ByteArray((range.last - offset + 1).toInt())
        size = range.size
        mime = kind
    }

    override fun URLSession(session: NSURLSession, dataTask: NSURLSessionDataTask, didReceiveData: NSData) {
        val room = bytes ?: return
        val more = didReceiveData.toByteArray()
        if (more.size > room.size - got) return dataTask.cancel()
        more.copyInto(room, got)
        got += more.size
    }

    override fun URLSession(session: NSURLSession, task: NSURLSessionTask, didCompleteWithError: NSError?) {
        val whole = bytes?.takeIf { didCompleteWithError == null && got == it.size }
        // A cancel is how this ends an answer it has no use for.
        val lost = didCompleteWithError != null && didCompleteWithError.code != NSURLErrorCancelled
        answer.resume(if (whole != null) WebRange.Part(whole, size, mime) else if (lost) WebRange.NoAnswer else end) { _, _, _ -> }
    }

    override fun URLSession(
        session: NSURLSession,
        task: NSURLSessionTask,
        willPerformHTTPRedirection: NSHTTPURLResponse,
        newRequest: NSURLRequest,
        completionHandler: (NSURLRequest?) -> Unit,
    ) = completionHandler(newRequest.takeIf { it.URL?.scheme?.lowercase() == "https" })
}

internal class ContentRange(val first: Long, val last: Long, val size: Long)

/** `bytes 0-99/1234`. Null for anything else, also for a file whose size the server does not tell. */
internal fun contentRange(text: String?): ContentRange? {
    val numbers = Regex("""bytes (\d{1,18})-(\d{1,18})/(\d{1,18})""").matchEntire(text?.trim().orEmpty()) ?: return null
    val (first, last, size) = numbers.destructured.toList().map(String::toLong)
    return ContentRange(first, last, size).takeIf { first <= last && last < size }
}
