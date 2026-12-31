@file:OptIn(BetaInteropApi::class)

package dev.usetroupe.android.feature.chat.transcript.media

import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ObjCSignatureOverride
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import platform.AVFoundation.*
import platform.Foundation.NSData
import platform.Foundation.NSError
import platform.Foundation.NSURL
import platform.Foundation.NSURLErrorCannotOpenFile
import platform.Foundation.NSURLErrorDomain
import platform.Foundation.dataWithBytes
import platform.UniformTypeIdentifiers.UTType
import platform.darwin.NSObject
import platform.darwin.dispatch_get_main_queue

/** What is asked for at once. A computer sends no more than its own step. */
private const val STEP_BYTES = 512 * 1024

/** Answers AVFoundation's requests for the bytes of a video that no server has. The [asset] does not keep it. */
internal class PartsToPlayer(private val parts: MediaParts) : NSObject(), AVAssetResourceLoaderDelegateProtocol {
    private val scope = MainScope()
    private val reads = HashMap<AVAssetResourceLoadingRequest, Job>()
    private val ending = parts.name.substringAfterLast('.', "").filter(Char::isLetterOrDigit)

    /** A scheme iOS does not know, else it asks for the address itself. */
    val asset = AVURLAsset.URLAssetWithURL(NSURL(string = "troupe-parts://computer/video.$ending"), options = Alone).also {
        it.resourceLoader.setDelegate(this, queue = dispatch_get_main_queue())
    }

    @ObjCSignatureOverride
    override fun resourceLoader(resourceLoader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource: AVAssetResourceLoadingRequest): Boolean {
        val request = shouldWaitForLoadingOfRequestedResource
        request.contentInformationRequest?.let {
            it.contentType = kind()
            it.contentLength = parts.size
            it.byteRangeAccessSupported = true
        }
        reads[request] = scope.launch {
            if (answer(request.dataRequest)) request.finishLoading() else request.finishLoadingWithError(NSError(NSURLErrorDomain, NSURLErrorCannotOpenFile, null))
            reads -= request
        }
        return true
    }

    /** A server often says only that it is some file. */
    private fun kind(): String? {
        val said = parts.mime?.takeIf { it.startsWith("video/") || it.startsWith("audio/") }?.let(UTType::typeWithMIMEType)
        return (said?.takeUnless { it.dynamic } ?: UTType.typeWithFilenameExtension(ending))?.identifier
    }

    private suspend fun answer(wanted: AVAssetResourceLoadingDataRequest?): Boolean {
        wanted ?: return true
        val end = if (wanted.requestsAllDataToEndOfResource) parts.size else minOf(parts.size, wanted.requestedOffset + wanted.requestedLength)
        while (wanted.currentOffset < end) {
            val bytes = parts.read(wanted.currentOffset, minOf(end - wanted.currentOffset, STEP_BYTES.toLong()).toInt())
            if (bytes == null || bytes.isEmpty()) return false
            wanted.respondWithData(bytes.usePinned { NSData.dataWithBytes(it.addressOf(0), bytes.size.toULong()) })
        }
        return true
    }

    @ObjCSignatureOverride
    override fun resourceLoader(resourceLoader: AVAssetResourceLoader, didCancelLoadingRequest: AVAssetResourceLoadingRequest) {
        reads.remove(didCancelLoadingRequest)?.cancel()
    }

    fun close() {
        reads.values.forEach(Job::cancel)
        reads.clear()
        scope.launch { parts.close() }
    }
}
