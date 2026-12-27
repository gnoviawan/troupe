package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.currentCompositionLocalContext
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier

/** The layer a [TranscriptOverlayBox] draws over everything it wraps. */
@Stable
class TranscriptOverlay internal constructor() {
    internal var content: (@Composable () -> Unit)? by mutableStateOf(null)
}

val LocalTranscriptOverlay = staticCompositionLocalOf<TranscriptOverlay?> { null }

/**
 * Wraps a chat screen, its header included, so the transcript's actions sheet and its scrim cover
 * the header too (mockup `c-message-actions`: a stray tap can't reach the header behind the sheet).
 * Without one, the sheet covers the transcript only.
 */
@Composable
fun TranscriptOverlayBox(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val overlay = remember { TranscriptOverlay() }
    Box(modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalTranscriptOverlay provides overlay) { content() }
        overlay.content?.invoke()
    }
}

/**
 * Draws [content] in the nearest [TranscriptOverlayBox], or in place when there is none. It keeps the
 * composition locals of where it is called, so a sheet still finds its `SheetHost`.
 */
@Composable
internal fun AboveHeader(content: @Composable () -> Unit) {
    val overlay = LocalTranscriptOverlay.current
    if (overlay == null) {
        content()
        return
    }
    val latest by rememberUpdatedState(content)
    val locals by rememberUpdatedState(currentCompositionLocalContext)
    DisposableEffect(overlay) {
        val slot: @Composable () -> Unit = {
            CompositionLocalProvider(locals) {
                // One drawn from in here goes in place, on top of this.
                CompositionLocalProvider(LocalTranscriptOverlay provides null) { latest() }
            }
        }
        overlay.content = slot
        onDispose { if (overlay.content === slot) overlay.content = null }
    }
}
