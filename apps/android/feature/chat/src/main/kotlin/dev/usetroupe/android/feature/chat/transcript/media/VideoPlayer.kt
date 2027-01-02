package dev.usetroupe.android.feature.chat.transcript.media

import android.graphics.SurfaceTexture
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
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
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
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
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import java.io.IOException
import kotlinx.coroutines.delay

/** One video's [MediaPlayer]: it starts as soon as it has both its bytes and a surface to draw on. */
@Stable
private class VideoPlayback(source: String) {
    var playing by mutableStateOf(false)
        private set
    var failed by mutableStateOf(false)
        private set
    var ratio by mutableFloatStateOf(0f)
        private set
    var positionMs by mutableLongStateOf(0L)
        private set
    var durationMs by mutableLongStateOf(0L)
        private set

    private var prepared = false

    /** Off once the page or the app is left, also when that is before the video is ready. */
    private var wanted = true
    private val player = MediaPlayer().apply {
        setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
        setOnVideoSizeChangedListener { _, width, height -> if (width > 0 && height > 0) ratio = width.toFloat() / height }
        setOnPreparedListener {
            prepared = true
            durationMs = it.duration.toLong().coerceAtLeast(0)
            if (wanted) play()
        }
        setOnCompletionListener {
            playing = false
            positionMs = durationMs
        }
        setOnErrorListener { _, _, _ ->
            playing = false
            failed = true
            true
        }
    }

    init {
        try {
            player.setDataSource(source)
            player.prepareAsync()
        } catch (_: IOException) {
            failed = true
        } catch (_: IllegalArgumentException) {
            failed = true
        }
    }

    fun drawOn(surface: Surface?) = player.setSurface(surface)

    fun play() {
        wanted = true
        if (!prepared || failed) return
        player.start()
        playing = true
    }

    fun pause() {
        wanted = false
        if (playing) player.pause()
        playing = false
    }

    fun syncPosition() {
        if (prepared && !failed) positionMs = player.currentPosition.toLong()
    }

    fun release() = player.release()
}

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
    val ready = state as? PlayState.Ready
    when {
        failed != null -> MediaFailedChip(item.name, failed.why, plays = true)
        ready != null -> Playing(item, ready.source, current)
        else -> {
            val info = rememberVideoInfo(item.url)
            info?.poster?.let { Image(it, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
            when {
                !wanted && info?.failure != null -> MediaFailedChip(item.name, info.failure, plays = true)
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
private fun Playing(item: ReplyMediaItem, source: String, current: Boolean) {
    val playback = remember(source) { VideoPlayback(source) }
    DisposableEffect(playback) { onDispose { playback.release() } }
    LaunchedEffect(playback, current) { if (!current) playback.pause() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { playback.pause() }
    LaunchedEffect(playback, playback.playing) {
        while (playback.playing) {
            playback.syncPosition()
            delay(200)
        }
    }
    if (playback.failed) return MediaFailedChip(item.name, MediaFailure.Broken, plays = true)
    val colors = TroupeTheme.colors
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        AndroidView(
            factory = { context -> TextureView(context).apply { surfaceTextureListener = SurfaceTo(playback) } },
            modifier = (if (playback.ratio > 0f) Modifier.aspectRatio(playback.ratio) else Modifier.fillMaxSize()),
        )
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
            val part = if (playback.durationMs > 0) (playback.positionMs.toFloat() / playback.durationMs).coerceIn(0f, 1f) else 0f
            Box(Modifier.weight(1f).height(3.dp).clip(CircleShape).background(colors.foreground.copy(alpha = 0.25f))) {
                Box(Modifier.fillMaxHeight().fillMaxWidth(part).background(colors.foreground))
            }
            Text(
                "${formatDuration(playback.positionMs)} / ${formatDuration(playback.durationMs)}",
                style = TroupeTheme.typography.numeric,
                color = colors.foreground,
                maxLines = 1,
                modifier = Modifier.padding(start = 12.dp),
            )
        }
    }
}

private class SurfaceTo(private val playback: VideoPlayback) : TextureView.SurfaceTextureListener {
    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) = playback.drawOn(Surface(texture))

    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) = Unit

    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean = true

    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit
}
