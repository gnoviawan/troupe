@file:OptIn(ExperimentalForeignApi::class)

package dev.usetroupe.android.core.net

import kotlinx.cinterop.CPointer
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.suspendCancellableCoroutine
import platform.Foundation.*
import platform.darwin.NSObject
import platform.posix.FILE
import platform.posix.fclose
import platform.posix.fopen
import platform.posix.fwrite

/** A file from the web at [path]. Whoever asked for it deletes it. */
class WebFile(val path: String, val mime: String?, val size: Long)

/**
 * The file behind [url]. Null when it cannot be had, or once it is longer than [most] bytes, unpacked and
 * whatever the server says of its length. A redirect may not leave https.
 */
suspend fun downloadFile(url: String, most: Long): WebFile? {
    val address = NSURL.URLWithString(url) ?: return null
    return suspendCancellableCoroutine { answer ->
        val configuration = privateSessionConfiguration().apply { timeoutIntervalForRequest = 20.0 }
        val session = NSURLSession.sessionWithConfiguration(configuration, delegate = Download(most, answer), delegateQueue = null)
        val task = session.dataTaskWithURL(address)
        answer.invokeOnCancellation { task.cancel() }
        task.resume()
        // Else the session keeps its delegate for good.
        session.finishTasksAndInvalidate()
    }
}

/** Writes the file itself: a download task of the system may count what came over the wire, and not what it unpacked. */
private class Download(private val most: Long, private val answer: CancellableContinuation<WebFile?>) : NSObject(), NSURLSessionDataDelegateProtocol {
    private val path = "${NSTemporaryDirectory()}web-${NSUUID().UUIDString}"
    private var file: CPointer<FILE>? = null
    private var mime: String? = null
    private var size = 0L

    override fun URLSession(
        session: NSURLSession,
        dataTask: NSURLSessionDataTask,
        didReceiveResponse: NSURLResponse,
        completionHandler: (NSURLSessionResponseDisposition) -> Unit,
    ) {
        // An answer of many parts comes here once for each of them, and is no file.
        if (file != null) return completionHandler(NSURLSessionResponseCancel)
        if ((didReceiveResponse as? NSHTTPURLResponse)?.statusCode in 200L..299L) file = fopen(path, "wb")
        mime = didReceiveResponse.MIMEType
        completionHandler(if (file == null) NSURLSessionResponseCancel else NSURLSessionResponseAllow)
    }

    override fun URLSession(session: NSURLSession, dataTask: NSURLSessionDataTask, didReceiveData: NSData) {
        if (size > most) return
        size += didReceiveData.length.toLong()
        // Shorter when the phone is full.
        if (size > most || fwrite(didReceiveData.bytes, 1u, didReceiveData.length, file) != didReceiveData.length) dataTask.cancel()
    }

    /** Always the last word, also after a download that went well. */
    override fun URLSession(session: NSURLSession, task: NSURLSessionTask, didCompleteWithError: NSError?) {
        val whole = file?.let(::fclose) == 0 && didCompleteWithError == null && size <= most
        if (!whole) delete()
        answer.resume(if (whole) WebFile(path, mime, size) else null) { _, unread, _ -> if (unread != null) delete() }
    }

    override fun URLSession(
        session: NSURLSession,
        task: NSURLSessionTask,
        willPerformHTTPRedirection: NSHTTPURLResponse,
        newRequest: NSURLRequest,
        completionHandler: (NSURLRequest?) -> Unit,
    ) = completionHandler(newRequest.takeIf { it.URL?.scheme?.lowercase() == "https" })

    private fun delete() {
        NSFileManager.defaultManager.removeItemAtPath(path, error = null)
    }
}
