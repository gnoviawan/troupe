package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.coroutines.delay

/** One video playing. It starts by itself as soon as it has both its bytes and a place to draw on. */
@Stable
internal interface VideoPlayback {
    val playing: Boolean

    /** Why it does not play. */
    val failure: MediaFailure?

    /** It plays as soon as more of it came. */
    val waits: Boolean get() = false

    /** Width over height, 0 until it is known. */
    val ratio: Float
    val positionMs: Long
    val durationMs: Long

    fun play()
    fun pause()

    /** Brings [positionMs] up to date. */
    fun syncPosition()
    fun release()

    /** Goes to a place in milliseconds. Null on a phone where the bar only shows. */
    val seek: ((Long) -> Unit)? get() = null

    @Composable
    fun Picture(modifier: Modifier)
}

internal expect fun videoPlayback(of: PlayState.Playable): VideoPlayback

/**
 * A video in the viewer. It loads and plays once it is [current] and was tapped here or in the chat
 * ([start]); a page swiped to waits for a tap, since a video of the computer can be a lot to load.
 */
@Composable
internal fun VideoPage(item: ReplyMediaItem, current: Boolean, start: Boolean) {
    var wanted by remember(item.url) { mutableStateOf(start) }
    val loader = LocalMediaLoader.current
    var state by remember(item.url) { mutableStateOf<PlayState?>(null) }
    LaunchedEffect(item.url, wanted, loader) { if (wanted) loader.play(item.url).collect { state = it } }
    val failed = state as? PlayState.Failed
    val ready = state as? PlayState.Playable
    when {
        failed != null -> ViewerFailedChip(item.name, failed.why, plays = true)
        ready != null -> Playing(item, ready, current)
        else -> {
            val info = rememberVideoInfo(item.url)
            info?.poster?.let { Image(it, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
            when {
                !wanted && info?.failure != null -> ViewerFailedChip(item.name, info.failure, plays = true)
                !wanted -> PlayDisc(Modifier.clip(CircleShape).clickable(role = Role.Button, onClickLabel = "Play") { wanted = true }.semantics { contentDescription = "Play" })
                else -> LoadingVideo(state as? PlayState.Loading)
            }
        }
    }
}

@Composable
private fun LoadingVideo(loading: PlayState.Loading?) {
    Row(
        Modifier
            .clip(CircleShape)
            .background(TroupeTheme.colors.background.copy(alpha = 0.6f))
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeSpinner(size = 16.dp)
        val sizes = loading?.takeIf { it.size > 0 }?.let { "${formatFileSize(it.read)} of ${formatFileSize(it.size)}" }
        Text(sizes ?: "Loading video", style = TroupeTheme.typography.numeric, color = TroupeTheme.colors.foreground, maxLines = 1)
    }
}

@Composable
private fun Playing(item: ReplyMediaItem, of: PlayState.Playable, current: Boolean) {
    val playback = remember(of) { videoPlayback(of) }
    DisposableEffect(playback) { onDispose { playback.release() } }
    LaunchedEffect(playback, current) { if (!current) playback.pause() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { playback.pause() }
    LaunchedEffect(playback, playback.playing) {
        while (playback.playing) {
            playback.syncPosition()
            delay(200)
        }
    }
    playback.failure?.let { return ViewerFailedChip(item.name, it, plays = true) }
    val colors = TroupeTheme.colors
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        playback.Picture(if (playback.ratio > 0f) Modifier.aspectRatio(playback.ratio) else Modifier.fillMaxSize())
        if (playback.waits) TroupeSpinner(size = 24.dp)
        Row(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .background(colors.background.copy(alpha = 0.6f))
                .padding(end = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val action = if (playback.playing) "Pause" else "Play"
            Box(
                Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .clickable(role = Role.Button) { if (playback.playing) playback.pause() else playback.play() }
                    .semantics { contentDescription = action },
                contentAlignment = Alignment.Center,
            ) {
                if (playback.playing) {
                    Icon(TroupeIcons.Pause, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(18.dp))
                } else {
                    PlayGlyph(16.dp, colors.foreground)
                }
            }
            val seek = playback.seek?.takeIf { playback.durationMs > 0 }
            var held by remember(playback) { mutableStateOf<Float?>(null) }
            val part = held ?: if (playback.durationMs > 0) (playback.positionMs.toFloat() / playback.durationMs).coerceIn(0f, 1f) else 0f
            val bar: @Composable (Modifier) -> Unit = { modifier ->
                Box(modifier.height(3.dp).clip(CircleShape).background(colors.foreground.copy(alpha = 0.25f))) {
                    Box(Modifier.fillMaxHeight().fillMaxWidth(part).background(colors.foreground))
                }
            }
            if (seek == null) {
                bar(Modifier.weight(1f))
            } else {
                val go = { to: Float -> seek((to * playback.durationMs).toLong()) }
                Box(
                    Modifier.weight(1f).height(48.dp).seekable(playback, taps = true, onHeld = { held = it }, onSeek = go).seekSemantics(part, go),
                    contentAlignment = Alignment.Center,
                ) { bar(Modifier.fillMaxWidth()) }
            }
            Text(
                "${formatDuration((held?.let { it * playback.durationMs })?.toLong() ?: playback.positionMs)} / ${formatDuration(playback.durationMs)}",
                style = TroupeTheme.typography.numeric,
                color = colors.foreground,
                maxLines = 1,
                modifier = Modifier.padding(start = 12.dp),
            )
        }
    }
}
