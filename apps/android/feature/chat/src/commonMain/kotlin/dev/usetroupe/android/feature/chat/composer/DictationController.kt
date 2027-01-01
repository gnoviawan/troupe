package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.usetroupe.android.core.data.session.DictationSettings
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** The microphone permission, asked by the composable that owns the launcher. */
internal interface Microphone {
    val granted: Boolean

    /** Asks for the first time; the answer comes back through [DictationController.onMicrophone]. */
    fun ask()

    /** Asks after a refusal, in the system settings when the phone no longer shows the dialog. */
    fun askAgain()
}

/** What dictation needs of the phone. */
internal interface DictationPhone {
    val microphone: Microphone

    /** A new one for each [DictationController]; null when the phone has no speech recognizer. */
    fun engine(): SpeechEngine?

    fun languages(): PhoneLanguages

    /** Place it for as long as [microphone] may ask: the answer goes to [onAnswer]. */
    @Composable
    fun OnMicrophone(onAnswer: (granted: Boolean) -> Unit)
}

@Composable
internal expect fun rememberDictationPhone(): DictationPhone

/** Keeps the screen from going dark by itself while [on]. */
@Composable
internal expect fun KeepScreenOn(on: Boolean)

/** How long the first session waits to hear which languages the recognizer knows. */
private const val SUPPORT_WAIT_MS = 600L

/** Sessions in a row that hear nothing before dictation says so, when there are no words yet. */
private const val SILENT_LIMIT = 2

/** This long without a word is a phone left on the table, not a pause: the microphone goes off, the words stay. */
private const val LEFT_ALONE_MS = 120_000L

/** A session over this fast heard nothing because it failed, not because the user paused. */
private const val RAPID_MS = 1_000L
private const val RAPID_LIMIT = 3
private const val BUSY_LIMIT = 3
private const val RETRY_MS = 400L

/**
 * Dictation from the mic to Use. The recognizer ends a session at a pause, so this opens sessions
 * one after another and joins their words until the user presses Use or ×. A refusal is first tried
 * another way (again when busy, offline when there is no network, without the optional extras);
 * after that the row says what happened and keeps the words.
 */
@Stable
internal class DictationController(
    /** Null when the phone has no speech recognizer. */
    private val engine: SpeechEngine?,
    private val microphone: Microphone,
    private val settings: DictationSettings,
    private val phone: () -> PhoneLanguages,
    private val scope: CoroutineScope,
    private val clock: () -> Long,
) : VoiceInput {
    override var phase: VoicePhase by mutableStateOf(if (engine == null) VoicePhase.Unavailable else VoicePhase.Idle)
        private set
    override var languages: VoiceLanguages by mutableStateOf(VoiceLanguages())
        private set

    var vocabulary: () -> List<String> = { emptyList() }

    /** One recognizer session: what it settled so far and whether it heard anything. */
    private class Session(val openedAt: Long) {
        val segments = mutableListOf<String>()
        var heard = false
    }

    /** What went wrong since the last words, and the fallbacks in use. */
    private data class Tries(
        val silent: Int = 0,
        val rapid: Int = 0,
        val busy: Int = 0,
        val offline: Boolean = false,
        val plain: Boolean = false,
    )

    private var session: Session? = null
    private var opening: Job? = null
    private var tries = Tries()
    private var here = PhoneLanguages(emptyList())
    private var known: SpeechSupport? = null
    private var answer: CompletableDeferred<SpeechSupport?>? = null

    /** The language whose finished download goes on with the dictation that asked for it; leaving or ending that withdraws it. */
    private var awaited: String? = null

    /** The timer runs from [since], on top of the [earlier] time before the last stop. */
    private var since = 0L
    private var earlier = 0L
    private var lastHeardAt = 0L

    private val listening: VoicePhase.Listening? get() = phase as? VoicePhase.Listening

    override fun start() {
        if (engine == null || listening != null) return
        if (microphone.granted) begin() else microphone.ask()
    }

    fun onMicrophone(granted: Boolean) {
        when {
            listening != null -> if (granted) retry()
            granted -> begin()
            else -> phase = VoicePhase.Blocked
        }
    }

    override fun allow() {
        when {
            !microphone.granted -> microphone.askAgain()
            listening != null -> retry()
            else -> phase = VoicePhase.Idle
        }
    }

    private fun begin() {
        here = phone()
        refreshLanguages()
        earlier = 0L
        phase = VoicePhase.Listening()
        resume()
    }

    override fun retry() {
        if (listening?.problem == null) return
        // Android says nothing when a scheduled download ends, so ask what is installed now.
        if (languages.download?.state == DownloadState.Scheduled) answer = null
        resume()
    }

    /** Listens with a clean slate, keeping the words so far. */
    private fun resume() {
        tries = Tries()
        awaited = null
        if (languages.download?.state == DownloadState.Done) languages = languages.copy(download = null)
        since = clock()
        lastHeardAt = since
        update { it.copy(problem = null) }
        open()
    }

    override fun cancel() {
        awaited = null
        close()
        if (listening != null) phase = VoicePhase.Idle
    }

    override fun use(): String {
        val words = listening?.words.orEmpty()
        cancel()
        return words
    }

    /** The app left the screen, where a phone does not let it listen. */
    fun pause() {
        awaited = null
        if (listening != null && listening?.problem == null) stop(VoiceProblem.Paused)
    }

    /** Called while the row listens: the timer, and the limit on listening to nobody. */
    fun tick() {
        if (listening == null || listening?.problem != null) return
        if (clock() - lastHeardAt >= LEFT_ALONE_MS) return stop(VoiceProblem.Paused)
        update { it.copy(elapsedMs = earlier + clock() - since) }
    }

    fun release() {
        cancel()
        engine?.release()
    }

    override fun showLanguages() {
        here = phone()
        answer = null
        refreshLanguages()
        scope.launch {
            known = support().await()
            refreshLanguages()
        }
    }

    override fun pick(tag: String) {
        val changed = tag != languages.current
        scope.launch(start = CoroutineStart.UNDISPATCHED) { settings.setLanguage(tag) }
        refreshLanguages()
        val now = listening ?: return
        if (!changed && now.problem == null) return
        close()
        settle("")
        earlier = now.elapsedMs
        resume()
    }

    override fun download(tag: String) {
        if (listening?.problem == VoiceProblem.NotInstalled && languages.current == tag) awaited = tag
        engine?.download(tag) { state ->
            languages = languages.copy(download = LanguageDownload(tag, state))
            if (state == DownloadState.Done) scope.launch {
                answer = null
                known = support().await()
                refreshLanguages()
                if (awaited == tag) resume()
            }
        }
    }

    private fun support(): CompletableDeferred<SpeechSupport?> = answer ?: CompletableDeferred<SpeechSupport?>().also { asked ->
        answer = asked
        engine?.support { asked.complete(it) } ?: asked.complete(null)
    }

    private fun refreshLanguages() {
        val support = known
        val current = support.tagFor(settings.language.value ?: here.default)
        val own = here.spoken.map { support.tagFor(it) }
        val sameLanguage = own.indexOfFirst { languageOf(it) == languageOf(current) }
        val spoken = if (sameLanguage < 0) listOf(current) + own else own.mapIndexed { i, tag -> if (i == sameLanguage) current else tag }
        val installed = support?.installed.orEmpty()
        // Google's recognizer can refuse to list its languages. Android's own list stands in, so
        // Indonesian can be picked on an English phone; one the recognizer lacks shows as an error.
        val rest = (support?.all ?: here.offered).toSet() - spoken.toSet()
        languages = VoiceLanguages(
            current = current,
            spoken = spoken,
            others = rest.sortedWith(compareBy(::languageName, { regionName(it).orEmpty() })),
            downloadable = if (engine?.canDownload == true) spoken.filter { it in support?.downloadable.orEmpty() && it !in installed } else emptyList(),
            mixed = if (engine?.canMix == true && current in installed) spoken.filter { it != current && it in installed } else emptyList(),
            download = languages.download?.takeUnless { it.state == DownloadState.Scheduled && it.language in installed },
        )
    }

    private fun open(afterMs: Long = 0) {
        val engine = engine ?: return
        session = null
        opening?.cancel()
        opening = scope.launch {
            delay(afterMs)
            val firstAsk = answer == null
            val support = support()
            if (firstAsk) withTimeoutOrNull(SUPPORT_WAIT_MS) { support.join() }
            if (support.isCompleted) {
                known = support.await()
                refreshLanguages()
            }
            val next = Session(clock())
            session = next
            engine.start(
                SpeechRequest(
                    language = languages.current,
                    mixWith = languages.mixed,
                    vocabulary = vocabulary(),
                    offline = tries.offline,
                    plain = tries.plain,
                ),
            ) { event -> if (session === next) on(event, next) }
        }
    }

    private fun on(event: SpeechEvent, from: Session) {
        when (event) {
            is SpeechEvent.Level -> update { it.copy(levels = (it.levels + voiceLevel(event.rmsDb)).takeLast(VOICE_BARS)) }
            is SpeechEvent.Partial -> if (event.text.isNotBlank()) {
                heard(from)
                update { it.copy(partial = newInPartial(from.segments, event.text)) }
            }
            is SpeechEvent.Segment -> {
                if (event.text.isNotBlank()) heard(from)
                settle(event.text)
                from.segments += event.text
            }
            is SpeechEvent.Result -> {
                if (event.text.isNotBlank()) heard(from)
                settle(newInResult(from.segments, event.text))
                again(from)
            }
            SpeechEvent.SessionEnd -> {
                settle("")
                again(from)
            }
            is SpeechEvent.Failed -> {
                settle("")
                refused(event.error, from)
            }
        }
    }

    private fun heard(from: Session) {
        from.heard = true
        lastHeardAt = clock()
        tries = tries.copy(silent = 0, rapid = 0, busy = 0)
    }

    /** [words] join the text for good; with none, the partial the recognizer never confirmed does. */
    private fun settle(words: String) = update { it.copy(text = joinWords(it.text, words.ifBlank { it.partial }), partial = "") }

    /** The session ended at a pause: open the next one, unless nothing was ever heard. */
    private fun again(ended: Session) {
        val rapid = !ended.heard && clock() - ended.openedAt < RAPID_MS
        tries = tries.copy(silent = if (ended.heard) 0 else tries.silent + 1, rapid = if (rapid) tries.rapid + 1 else 0)
        // One more only, since a loud room is not a voice.
        val lastChance = tries.silent == SILENT_LIMIT && engine?.hasMore == true
        when {
            tries.rapid >= RAPID_LIMIT -> stop(VoiceProblem.Stopped)
            tries.silent >= SILENT_LIMIT && !rapid && listening?.words.isNullOrBlank() && !lastChance -> stop(VoiceProblem.NoSpeech)
            else -> open(if (rapid) RETRY_MS else 0)
        }
    }

    private fun refused(error: SpeechError, ended: Session) {
        val problem = when (error) {
            SpeechError.Silence -> return again(ended)
            SpeechError.Permission -> {
                if (listening?.words.isNullOrBlank()) {
                    close()
                    phase = VoicePhase.Blocked
                    return
                }
                // The banner would replace the words heard before the refusal.
                VoiceProblem.NotAllowed
            }
            SpeechError.Busy -> VoiceProblem.Busy
            SpeechError.Disconnected, SpeechError.Other -> VoiceProblem.Stopped
            SpeechError.Network -> VoiceProblem.Offline
            SpeechError.Microphone -> VoiceProblem.Microphone
            SpeechError.NotInstalled -> VoiceProblem.NotInstalled
            SpeechError.NotSupported -> VoiceProblem.NotSupported
        }
        val next = when (error) {
            SpeechError.Busy, SpeechError.Disconnected -> tries.copy(busy = tries.busy + 1).takeIf { it.busy < BUSY_LIMIT }
            SpeechError.Network -> tries.copy(offline = true).takeIf { !tries.offline && languages.current in known?.installed.orEmpty() }
            SpeechError.Other -> tries.copy(plain = true).takeIf { !tries.plain }
            // A switch to a language with no pack fails the session too, so try the picked one alone.
            SpeechError.NotInstalled, SpeechError.NotSupported -> tries.copy(plain = true).takeIf { !tries.plain && languages.mixed.isNotEmpty() }
            else -> null
        }
        if (next == null) return stop(problem)
        tries = next
        open(if (next.busy > 0) RETRY_MS else 0)
    }

    private fun stop(problem: VoiceProblem) {
        close()
        settle("")
        update { it.copy(problem = problem, elapsedMs = earlier + clock() - since) }
        earlier = listening?.elapsedMs ?: 0L
    }

    private fun close() {
        opening?.cancel()
        session = null
        engine?.stop()
    }

    private fun update(change: (VoicePhase.Listening) -> VoicePhase.Listening) {
        listening?.let { phase = change(it) }
    }
}
