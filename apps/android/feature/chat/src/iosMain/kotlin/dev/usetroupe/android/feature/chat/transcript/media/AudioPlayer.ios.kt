package dev.usetroupe.android.feature.chat.transcript.media

/** Nobody asks for it while [playsMedia] is false. */
internal actual fun audioPlayer(source: String, events: AudioEvents): AudioPlayer? = error("The iPhone app does not play sound yet")
