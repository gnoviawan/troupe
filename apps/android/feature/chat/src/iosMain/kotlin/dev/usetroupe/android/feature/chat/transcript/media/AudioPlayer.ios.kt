package dev.usetroupe.android.feature.chat.transcript.media

import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import platform.AVFoundation.AVURLAsset
import platform.Foundation.NSNotificationCenter
import platform.Foundation.NSOperationQueue
import platform.UIKit.UIApplicationDidEnterBackgroundNotification

private const val LOOK_MS = 100L

internal actual fun audioPlayer(source: String, mime: String?, events: AudioEvents): AudioPlayer? {
    val asset = assetOf(source, mime)
    if (asset == null) events.onError()
    return asset?.let { ClipAudio(it, events) }
}

private class ClipAudio(asset: AVURLAsset, private val events: AudioEvents) : AudioPlayer {
    private val clip = Clip(asset).also { it.onEnd = ::ended }
    private val scope = MainScope()
    private var watch: Job? = null
    private var told = false
    private val away = NSNotificationCenter.defaultCenter.addObserverForName(UIApplicationDidEnterBackgroundNotification, null, NSOperationQueue.mainQueue) {
        clip.pause()
    }

    init {
        play()
    }

    override val positionMs: Long get() = clip.positionMs
    override val seek: (Long) -> Unit = clip::seek

    override fun play() {
        clip.play()
        watch?.cancel()
        watch = scope.launch {
            do delay(LOOK_MS) while (look())
        }
    }

    /** False when there is nothing more to see. */
    private fun look(): Boolean {
        val goesOn = clip.failure == null && clip.staysOn()
        if (!told && clip.isReady) {
            told = true
            events.onStart(clip.durationMs.takeIf { it > 0 })
        }
        when {
            clip.failure != null -> events.onError()
            !goesOn -> events.onPause()
        }
        return goesOn
    }

    private fun ended() {
        watch?.cancel()
        events.onEnd()
    }

    override fun pause() {
        watch?.cancel()
        clip.pause()
    }

    override fun release() {
        scope.cancel()
        NSNotificationCenter.defaultCenter.removeObserver(away)
        clip.release()
    }
}
