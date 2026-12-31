package dev.usetroupe.android.feature.chat.transcript.media

/** The phone's player with one clip in it. */
internal interface AudioPlayer {
    val positionMs: Long

    fun play()
    fun pause()
    fun release()
}

/** What an [AudioPlayer] says of itself, on the main thread and never before it is there. */
internal interface AudioEvents {
    /** It plays; that begins by itself once the clip is ready. The length is null when the clip does not tell. */
    fun onStart(durationMs: Long?)

    /** It played to its end and is back at the start. */
    fun onEnd()

    fun onError()
}

/** [source] is a file or an address the phone's player opens. Null when it does not, and then [events] had its error. */
internal expect fun audioPlayer(source: String, events: AudioEvents): AudioPlayer?
