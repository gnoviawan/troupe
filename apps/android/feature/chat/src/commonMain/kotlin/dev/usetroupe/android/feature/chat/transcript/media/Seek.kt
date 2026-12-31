package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress

/**
 * A bar the finger moves along. Places are from 0 to 1. [onHeld] hears where the finger is, and null once it is
 * gone; [onSeek] where it was let go. Without [taps] a finger that does not move is somebody else's.
 */
internal fun Modifier.seekable(key: Any?, taps: Boolean, onHeld: (Float?) -> Unit, onSeek: (Float) -> Unit): Modifier = pointerInput(key, taps) {
    awaitEachGesture {
        val down = awaitFirstDown()
        fun place(x: Float) = if (size.width > 0) (x / size.width).coerceIn(0f, 1f) else 0f
        var at = place(down.position.x)
        if (taps) {
            down.consume()
        } else {
            val moved = awaitHorizontalTouchSlopOrCancellation(down.id) { change, _ -> change.consume() } ?: return@awaitEachGesture
            at = place(moved.position.x)
        }
        onHeld(at)
        val letGo = horizontalDrag(down.id) {
            at = place(it.position.x)
            it.consume()
            onHeld(at)
        }
        if (letGo) onSeek(at)
        onHeld(null)
    }
}

/** The same for a screen reader. */
internal fun Modifier.seekSemantics(at: Float, onSeek: (Float) -> Unit): Modifier = semantics {
    contentDescription = "Position"
    progressBarRangeInfo = ProgressBarRangeInfo(at, 0f..1f)
    setProgress {
        onSeek(it.coerceIn(0f, 1f))
        true
    }
}
