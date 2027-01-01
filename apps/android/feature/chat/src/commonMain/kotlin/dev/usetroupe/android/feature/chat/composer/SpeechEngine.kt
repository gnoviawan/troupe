package dev.usetroupe.android.feature.chat.composer

/** One listening session, as the recognizer is asked for it. */
internal data class SpeechRequest(
    val language: String,
    /** Languages the user may switch to mid-sentence; their packs must be on the phone. */
    val mixWith: List<String> = emptyList(),
    /** Names worth recognizing: projects, files, commands, agents. */
    val vocabulary: List<String> = emptyList(),
    /** Only the pack on this phone, for when there is no network. */
    val offline: Boolean = false,
    /** Without the optional extras, for a recognizer that failed with them. */
    val plain: Boolean = false,
)

internal sealed interface SpeechEvent {
    data class Level(val rmsDb: Float) : SpeechEvent

    data class Partial(val text: String) : SpeechEvent

    /** A finished stretch of speech; the session goes on. */
    data class Segment(val text: String) : SpeechEvent

    /** The session's last words. It is over. */
    data class Result(val text: String) : SpeechEvent

    /** A segmented session ended after its last [Segment]. */
    data object SessionEnd : SpeechEvent

    /** The session is over. */
    data class Failed(val error: SpeechError) : SpeechEvent
}

internal enum class SpeechError { Silence, Network, Busy, Disconnected, Microphone, Permission, NotInstalled, NotSupported, Other }

/** The phone's speech recognizer. Every call and callback is on the main thread. */
internal interface SpeechEngine {
    /** The recognizer can be asked to switch language mid-sentence (Android 14). */
    val canMix: Boolean

    /** The recognizer can be asked to fetch a language (Android 13). */
    val canDownload: Boolean

    /** Somebody spoke while no session listened, and the next one begins with that. */
    val hasMore: Boolean get() = false

    /** Opens a session; one still open is dropped, and nothing more comes from it. */
    fun start(request: SpeechRequest, onEvent: (SpeechEvent) -> Unit)

    fun stop()

    /** Null when the recognizer does not say. */
    fun support(onResult: (SpeechSupport?) -> Unit)

    fun download(language: String, onState: (DownloadState) -> Unit)

    fun release()
}
