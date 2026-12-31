package dev.usetroupe.android.feature.chat.transcript.media

import android.media.AudioAttributes
import android.media.MediaPlayer

/** [source] is a file or an address, as a [MediaPlayer] opens it. Null when it does not, and then [events] had its error. */
internal fun audioPlayer(source: String, events: AudioEvents): AudioPlayer? {
    val player = MediaPlayer()
    player.setAudioAttributes(
        AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build(),
    )
    player.setOnPreparedListener {
        val length = it.duration.toLong().takeIf { ms -> ms > 0 }
        it.start()
        events.onStart(length)
    }
    player.setOnCompletionListener {
        it.seekTo(0)
        events.onEnd()
    }
    player.setOnErrorListener { _, _, _ ->
        events.onError()
        true
    }
    return try {
        player.setDataSource(source)
        player.prepareAsync()
        MediaPlayerAudio(player)
    } catch (_: Exception) {
        player.release()
        events.onError()
        null
    }
}

private class MediaPlayerAudio(private val player: MediaPlayer) : AudioPlayer {
    override val positionMs: Long get() = player.currentPosition.toLong()

    override fun play() = player.start()

    override fun pause() = player.pause()

    override fun release() = player.release()
}
