package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** The iPhone app does not play videos yet, and says so in the viewer. */
internal actual fun videoPlayback(source: String): VideoPlayback = NoPlayback

private object NoPlayback : VideoPlayback {
    override val playing = false
    override val failure = MediaFailure.NoPlayer
    override val ratio = 0f
    override val positionMs = 0L
    override val durationMs = 0L

    override fun play() = Unit

    override fun pause() = Unit

    override fun syncPosition() = Unit

    override fun release() = Unit

    @Composable
    override fun Picture(modifier: Modifier) = Box(modifier)
}
