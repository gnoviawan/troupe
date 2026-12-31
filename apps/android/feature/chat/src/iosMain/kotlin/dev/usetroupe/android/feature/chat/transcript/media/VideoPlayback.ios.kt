package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.UIKitInteropProperties
import androidx.compose.ui.viewinterop.UIKitView
import dev.usetroupe.android.core.design.LayerView
import platform.AVFoundation.AVPlayerLayer

internal actual fun videoPlayback(of: PlayState.Playable): VideoPlayback = when (of) {
    is PlayState.Ready -> assetOf(of.source, of.mime)?.let { ClipVideo(Clip(it)) } ?: NoVideo
    is PlayState.InParts -> PartsToPlayer(of.parts).let { ClipVideo(Clip(it.asset), it) }
}

/** @param bytes where the clip has them from, when not from a file or a server */
@Stable
private class ClipVideo(private val clip: Clip, private val bytes: PartsToPlayer? = null) : VideoPlayback {
    override var playing by mutableStateOf(false)
        private set
    override var failure by mutableStateOf<MediaFailure?>(null)
        private set
    override var waits by mutableStateOf(true)
        private set
    override var ratio by mutableFloatStateOf(0f)
        private set
    override var positionMs by mutableLongStateOf(0L)
        private set
    override var durationMs by mutableLongStateOf(0L)
        private set

    init {
        clip.onEnd = {
            playing = false
            positionMs = durationMs
        }
        play()
    }

    override fun play() {
        clip.play()
        playing = true
    }

    override fun pause() {
        clip.pause()
        playing = false
        waits = false
    }

    /** It is asked as long as it is [playing], so everything the clip can say of itself is read here. */
    override fun syncPosition() {
        failure = clip.failure
        playing = failure == null && clip.staysOn()
        waits = playing && clip.waits
        ratio = clip.ratio
        durationMs = clip.durationMs
        positionMs = clip.positionMs
    }

    override val seek: (Long) -> Unit = { ms ->
        clip.seek(ms)
        positionMs = ms
    }

    override fun release() {
        clip.release()
        bytes?.close()
    }

    /** The bar and the button lie over it. */
    @Composable
    override fun Picture(modifier: Modifier) = UIKitView(
        factory = { LayerView(AVPlayerLayer.playerLayerWithPlayer(clip.player)) },
        modifier = modifier,
        properties = UIKitInteropProperties(isInteractive = false, isNativeAccessibilityEnabled = false),
    )
}

/** An address that is none. */
private object NoVideo : VideoPlayback {
    override val playing = false
    override val failure = MediaFailure.Broken
    override val ratio = 0f
    override val positionMs = 0L
    override val durationMs = 0L

    override fun play() = Unit

    override fun pause() = Unit

    override fun syncPosition() = Unit

    override fun release() = Unit

    @Composable
    override fun Picture(modifier: Modifier) = Unit
}
