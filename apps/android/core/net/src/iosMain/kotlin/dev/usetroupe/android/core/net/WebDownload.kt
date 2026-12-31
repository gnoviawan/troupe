@file:OptIn(ExperimentalForeignApi::class)

package dev.usetroupe.android.core.net

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.suspendCancellableCoroutine
import platform.Foundation.*
import platform.darwin.NSObject

/** A file from the web at [path]. Whoever asked for it deletes it. */
class WebFile(val path: String, val mime: String?, val size: Long)

/**
 * The file behind [url]. Null when it cannot be had, or once it is longer than [most] bytes, whatever the
 * server says of its length. A redirect may not leave https.
 */
suspend fun downloadFile(url: String, most: Long): WebFile? {
    val address = NSURL.URLWithString(url) ?: return null
    return suspendCancellableCoroutine { answer ->
        val configuration = privateSessionConfiguration().apply { timeoutIntervalForRequest = 20.0 }
        val session = NSURLSession.sessionWithConfiguration(configuration, delegate = Download(most, answer), delegateQueue = null)
        val task = session.downloadTaskWithURL(address)
        answer.invokeOnCancellation { task.cancel() }
        task.resume()
        // Else the session keeps its delegate for good.
        session.finishTasksAndInvalidate()
    }
}

private class Download(private val most: Long, private val answer: CancellableContinuation<WebFile?>) : NSObject(), NSURLSessionDownloadDelegateProtocol {
    private var got: WebFile? = null

    override fun URLSession(
        session: NSURLSession,
        downloadTask: NSURLSessionDownloadTask,
        didWriteData: Long,
        totalBytesWritten: Long,
        totalBytesExpectedToWrite: Long,
    ) {
        // The system deletes what is there of it.
        if (totalBytesWritten > most) downloadTask.cancel()
    }

    override fun URLSession(session: NSURLSession, downloadTask: NSURLSessionDownloadTask, didFinishDownloadingToURL: NSURL) {
        val reply = downloadTask.response as? NSHTTPURLResponse ?: return
        val files = NSFileManager.defaultManager
        // Not what came over the wire, which can be packed.
        val size = (didFinishDownloadingToURL.path?.let { files.attributesOfItemAtPath(it, error = null) }?.get(NSFileSize) as? NSNumber)?.longLongValue ?: return
        if (reply.statusCode !in 200L..299L || size > most) return
        // The system takes its own file back when this returns.
        val kept = "${NSTemporaryDirectory()}web-${NSUUID().UUIDString}"
        if (files.moveItemAtURL(didFinishDownloadingToURL, NSURL.fileURLWithPath(kept), error = null)) got = WebFile(kept, reply.MIMEType, size)
    }

    /** Always the last word, also after a download that went well. */
    override fun URLSession(session: NSURLSession, task: NSURLSessionTask, didCompleteWithError: NSError?) {
        answer.resume(got) { _, unread, _ -> unread?.let { NSFileManager.defaultManager.removeItemAtPath(it.path, error = null) } }
    }

    override fun URLSession(
        session: NSURLSession,
        task: NSURLSessionTask,
        willPerformHTTPRedirection: NSHTTPURLResponse,
        newRequest: NSURLRequest,
        completionHandler: (NSURLRequest?) -> Unit,
    ) = completionHandler(newRequest.takeIf { it.URL?.scheme?.lowercase() == "https" })
}
