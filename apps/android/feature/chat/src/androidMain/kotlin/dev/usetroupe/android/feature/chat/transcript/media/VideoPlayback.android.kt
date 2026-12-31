package dev.usetroupe.android.feature.chat.transcript.media

import android.graphics.SurfaceTexture
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import java.io.IOException

internal actual fun videoPlayback(of: PlayState.Playable): VideoPlayback = when (of) {
    is PlayState.Ready -> MediaPlayerVideo(of.source)
    is PlayState.InParts -> error("This phone gets its videos whole")
}

@Stable
private class MediaPlayerVideo(source: String) : VideoPlayback {
    override var playing by mutableStateOf(false)
        private set
    private var failed by mutableStateOf(false)
    override val failure get() = MediaFailure.Broken.takeIf { failed }
    override var ratio by mutableFloatStateOf(0f)
        private set
    override var positionMs by mutableLongStateOf(0L)
        private set
    override var durationMs by mutableLongStateOf(0L)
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

    override fun play() {
        wanted = true
        if (!prepared || failed) return
        player.start()
        playing = true
    }

    override fun pause() {
        wanted = false
        if (playing) player.pause()
        playing = false
    }

    override fun syncPosition() {
        if (prepared && !failed) positionMs = player.currentPosition.toLong()
    }

    override fun release() = player.release()

    @Composable
    override fun Picture(modifier: Modifier) = AndroidView(
        factory = { context -> TextureView(context).apply { surfaceTextureListener = SurfaceTo(this@MediaPlayerVideo) } },
        modifier = modifier,
    )
}

private class SurfaceTo(private val playback: MediaPlayerVideo) : TextureView.SurfaceTextureListener {
    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) = playback.drawOn(Surface(texture))

    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) = Unit

    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean = true

    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit
}
