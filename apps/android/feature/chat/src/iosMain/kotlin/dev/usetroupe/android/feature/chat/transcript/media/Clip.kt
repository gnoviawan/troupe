package dev.usetroupe.android.feature.chat.transcript.media

import dev.usetroupe.android.feature.chat.PhoneSound
import kotlinx.cinterop.useContents
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okio.FileSystem
import okio.IOException
import okio.Path.Companion.toPath
import platform.AVFoundation.*
import platform.CoreMedia.CMTimeGetSeconds
import platform.CoreMedia.CMTimeMake
import platform.Foundation.NSNotificationCenter
import platform.Foundation.NSNumber
import platform.Foundation.NSOperationQueue
import platform.Foundation.NSURL

/** How far beside the place asked for a video may go on, where it need not be unpacked from its last whole picture. */
private const val NEAR_MS = 250L

/**
 * One sound or video in an `AVPlayer`. iOS reports by key-value observing, which Kotlin cannot receive, so whoever
 * plays it looks at it from time to time. For the main thread.
 */
internal class Clip private constructor(asset: AVURLAsset, private val bytes: PartsToPlayer?) {
    var onEnd: () -> Unit = {}
    private val item = AVPlayerItem.playerItemWithAsset(asset)
    val player: AVPlayer = AVPlayer.playerWithPlayerItem(item)

    private var wanted = false
    private var started = false
    private var ended = false

    /** Where it goes, until it is there: the player still names the place before. */
    private var goal: Long? = null
    private val listener = NSNotificationCenter.defaultCenter.addObserverForName(AVPlayerItemDidPlayToEndTimeNotification, item, NSOperationQueue.mainQueue) {
        pause()
        ended = true
        onEnd()
    }

    val isReady get() = item.status == AVPlayerItemStatusReadyToPlay
    val waits get() = wanted && (!started || player.timeControlStatus == AVPlayerTimeControlStatusWaitingToPlayAtSpecifiedRate)
    val positionMs: Long get() = goal ?: CMTimeGetSeconds(player.currentTime()).toMillis()

    /** 0 while it is not known, and for a stream without an end. */
    val durationMs: Long get() = CMTimeGetSeconds(item.duration).toMillis()

    /** Width over height, upright; 0 until it is known. */
    val ratio: Float get() = item.presentationSize.useContents { if (width > 0 && height > 0) (width / height).toFloat() else 0f }

    val failure: MediaFailure?
        get() = if (item.status == AVPlayerItemStatusFailed) failureOf(item.error?.domain, item.error?.code) else null

    /** Whether it still plays, or will as soon as it can. iOS pauses it for a call, or when the headphones go. */
    fun staysOn(): Boolean {
        if (started && player.timeControlStatus == AVPlayerTimeControlStatusPaused) pause()
        return wanted
    }

    fun play() {
        wanted = true
        PhoneSound.take(this, onLost = ::pause)
        PhoneSound.forPlaying {
            if (!wanted) return@forPlaying
            if (ended) seek(0)
            player.play()
            started = true
        }
    }

    fun pause() {
        wanted = false
        started = false
        player.pause()
        PhoneSound.give(this)
    }

    fun seek(ms: Long) {
        ended = false
        goal = ms
        val near = CMTimeMake(NEAR_MS, 1000)
        player.seekToTime(CMTimeMake(ms, 1000), toleranceBefore = near, toleranceAfter = near) { _ -> if (goal == ms) goal = null }
    }

    fun release() {
        pause()
        NSNotificationCenter.defaultCenter.removeObserver(listener)
        player.replaceCurrentItemWithPlayerItem(null)
        bytes?.close()
    }

    companion object {
        fun of(playable: PlayState.Playable): Clip = when (playable) {
            is PlayState.Ready -> Clip(assetOf(playable.source, playable.mime), null)
            is PlayState.InParts -> PartsToPlayer(playable.parts).let { Clip(it.asset, it) }
        }
    }
}

private fun Double.toMillis(): Long = if (isFinite()) (this * 1000).toLong().coerceAtLeast(0) else 0

/** What is no fault of the bytes is one of the phone, which has no reader for them. */
internal fun failureOf(domain: String?, code: Long?): MediaFailure =
    if (domain == AVFoundationErrorDomain && (code == AVErrorFileFormatNotRecognized || code == AVErrorDecoderNotFound)) MediaFailure.NoPlayer else MediaFailure.Broken

/**
 * The file at [path]. AVFoundation goes by its ending, unless it is told its [mime]. It never gets an address of the
 * web: it follows a redirect to anywhere, also to plain http at home. Those come through [asAsset]. Of a list of
 * addresses it gets nothing.
 */
fun assetOf(path: String, mime: String? = null): AVURLAsset {
    val file = if (isPlaylist(startOf(path))) NOTHING else path
    return AVURLAsset.URLAssetWithURL(NSURL.fileURLWithPath(file), Alone + mime?.takeIf { it in AVURLAsset.audiovisualMIMETypes() }?.let { mapOf(AVURLAssetOverrideMIMETypeKey to it) }.orEmpty())
}

private const val NOTHING = "/dev/null"

private fun startOf(path: String): ByteArray = try {
    FileSystem.SYSTEM.read(path.toPath()) {
        request(LIST_BYTES.toLong())
        readByteArray(minOf(buffer.size, LIST_BYTES.toLong()))
    }
} catch (_: IOException) {
    ByteArray(0)
}

/** A video can name other files as parts of itself. None of them is read. */
internal val Alone: Map<Any?, Any> = mapOf(AVURLAssetReferenceRestrictionsKey to NSNumber(unsignedInteger = AVAssetReferenceRestrictionForbidAll))

/** Lends [use] these bytes as AVFoundation reads them, and closes them. */
suspend fun <T> MediaParts.asAsset(use: suspend (AVURLAsset) -> T): T = withContext(Dispatchers.Main) {
    val bytes = PartsToPlayer(this@asAsset)
    try {
        use(bytes.asset)
    } finally {
        bytes.close()
    }
}
