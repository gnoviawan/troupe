package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.net.toByteArray
import dev.usetroupe.android.core.net.toNSData
import kotlinx.atomicfu.locks.SynchronizedObject
import kotlinx.atomicfu.locks.synchronized
import platform.Foundation.*
import platform.darwin.DISPATCH_QUEUE_PRIORITY_DEFAULT
import platform.darwin.NSObject
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_global_queue

/**
 * `NSURLSessionWebSocketTask` WebSockets, the iOS [SocketFactory]. As on Android, no `Origin`
 * header is sent and binary frames are dropped. Each socket owns its session, which it
 * invalidates once the socket ends.
 */
class NsUrlSessionSocketFactory : SocketFactory {
    override fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket {
        val socket = NsUrlSessionSocket(listener)
        val target = NSURL.URLWithString(url)
        if (target == null) {
            // Asynchronous like every other socket outcome: callers attach before the first callback.
            dispatch_async(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT.toLong(), 0u)) {
                socket.end(DisconnectReason.Transport("invalid socket URL"))
            }
            return socket
        }
        val request = NSMutableURLRequest.requestWithURL(target)
        for ((name, value) in headers) request.setValue(value, forHTTPHeaderField = name)
        val session = NSURLSession.sessionWithConfiguration(
            NSURLSessionConfiguration.defaultSessionConfiguration,
            delegate = socket.delegate,
            delegateQueue = NSOperationQueue(),
        )
        socket.start(session.webSocketTaskWithRequest(request))
        return socket
    }
}

private class NsUrlSessionSocket(private val listener: SocketListener) : FrameSocket {
    private val lock = SynchronizedObject()
    private var task: NSURLSessionWebSocketTask? = null
    private var ended = false

    /** The session delegate; the session holds it until the socket ends. */
    val delegate: NSURLSessionWebSocketDelegateProtocol = Delegate(this)

    fun start(task: NSURLSessionWebSocketTask) {
        synchronized(lock) { this.task = task }
        task.resume()
        receive(task)
    }

    private fun receive(task: NSURLSessionWebSocketTask) {
        task.receiveMessageWithCompletionHandler { message, error ->
            // A receive error ends the task; the delegate reports how.
            if (error == null && message != null) {
                val text = message.string
                if (text != null && !isEnded()) listener.onText(text)
                receive(task)
            }
        }
    }

    override fun send(text: String): Boolean {
        val current = synchronized(lock) { if (ended) null else task } ?: return false
        current.sendMessage(NSURLSessionWebSocketMessage(string = text)) { error ->
            if (error != null) {
                end(DisconnectReason.Transport(error.localizedDescription))
                current.cancel()
            }
        }
        return true
    }

    override fun close(code: Int, reason: String) {
        synchronized(lock) { task }?.cancelWithCloseCode(code.toLong(), reason.encodeToByteArray().toNSData())
    }

    fun opened() {
        if (!isEnded()) listener.onOpen()
    }

    fun closed(code: Int, reason: String) {
        if (markEnded()) listener.onClosed(code, reason)
    }

    fun end(reason: DisconnectReason) {
        if (markEnded()) listener.onFailure(reason)
    }

    private fun isEnded(): Boolean = synchronized(lock) { ended }

    private fun markEnded(): Boolean = synchronized(lock) {
        if (ended) false else {
            ended = true
            true
        }
    }
}

/** Forwards session callbacks; Kotlin/Native cannot mix Objective-C and Kotlin supertypes. */
private class Delegate(private val socket: NsUrlSessionSocket) : NSObject(), NSURLSessionWebSocketDelegateProtocol {
    override fun URLSession(session: NSURLSession, webSocketTask: NSURLSessionWebSocketTask, didOpenWithProtocol: String?) {
        socket.opened()
    }

    override fun URLSession(
        session: NSURLSession,
        webSocketTask: NSURLSessionWebSocketTask,
        didCloseWithCode: NSURLSessionWebSocketCloseCode,
        reason: NSData?,
    ) {
        socket.closed(didCloseWithCode.toInt(), reason?.toByteArray()?.decodeToString().orEmpty())
    }

    override fun URLSession(session: NSURLSession, task: NSURLSessionTask, didCompleteWithError: NSError?) {
        val response = task.response as? NSHTTPURLResponse
        if (didCompleteWithError != null) {
            socket.end(upgradeFailure(response?.statusCode?.toInt(), response?.valueForHTTPHeaderField("Retry-After"), didCompleteWithError.localizedDescription))
        } else {
            socket.closed(NORMAL_CLOSURE, "")
        }
        session.finishTasksAndInvalidate()
    }
}

private const val NORMAL_CLOSURE = 1000
