package dev.usetroupe.android.feature.chat.transcript.media

/** The iPhone app does not play sound yet, and says so where it was asked to. */
internal actual fun audioPlayer(source: String, events: AudioEvents): AudioPlayer? {
    events.onError()
    return null
}
