package dev.usetroupe.android.feature.chat.composer

import kotlin.math.log10
import kotlin.math.sqrt
import kotlin.time.TimeSource
import kotlinx.cinterop.get
import platform.AVFAudio.AVAudioPCMBuffer
import platform.Foundation.NSError
import platform.Foundation.NSLocale
import platform.Foundation.NSURLErrorDomain
import platform.Foundation.localeIdentifier
import platform.Speech.SFSpeechAudioBufferRecognitionRequest
import platform.Speech.SFSpeechRecognitionResult
import platform.Speech.SFSpeechRecognitionTask
import platform.Speech.SFSpeechRecognitionTaskHintDictation
import platform.Speech.SFSpeechRecognizer

/** What is said while no session listens waits for the next one, up to about eight seconds of it. */
private const val WAITING_BUFFERS = 100

/** Apple's service ends a session after a minute, one on the phone goes on. */
private const val LONGEST_ONLINE_MS = 50_000L

/** The most names iOS takes. */
private const val MOST_NAMES = 100

/**
 * [SpeechEngine] on the phone's `SFSpeechRecognizer`. A language that iOS can recognize by itself never leaves the
 * phone; for any other iOS asks Apple's service. It fetches languages when it wants to and reports nothing of it.
 *
 * iOS keeps a session open until it is told that nobody speaks any more, so [SpeechPace] ends it at a pause, as
 * Android's recognizer does by itself. The microphone stays on in between.
 */
internal class AppleSpeechEngine : SpeechEngine {
    override val canMix = false
    override val canDownload = false
    override val hasMore: Boolean get() = waiting.any { isVoice(it.loudness()) }

    private var recorder: SpeechRecorder? = null
    private var session: Session? = null
    private val waiting = ArrayDeque<AVAudioPCMBuffer>()

    override fun start(request: SpeechRequest, onEvent: (SpeechEvent) -> Unit) {
        session?.drop()
        if (request.language !in recognized()) {
            stop()
            return onEvent(SpeechEvent.Failed(SpeechError.NotSupported))
        }
        val next = Session(request, onEvent)
        session = next
        next.begin()
        if (session !== next) return
        if (recorder == null) recorder = SpeechRecorder(::hear, ::lost).also { it.start() }
        while (waiting.isNotEmpty() && session === next && next.listens) next.hear(waiting.removeFirst())
    }

    private fun hear(buffer: AVAudioPCMBuffer) {
        val open = session
        if (open?.listens == true) return open.hear(buffer)
        waiting += buffer
        if (waiting.size > WAITING_BUFFERS) waiting.removeFirst()
        // Last, since the next session takes at once what waits.
        open?.keepPace()
    }

    /** The next session begins with a new one. */
    private fun lost(error: SpeechError) {
        recorder?.stop()
        recorder = null
        session?.end(SpeechEvent.Failed(error))
    }

    override fun stop() {
        session?.drop()
        recorder?.stop()
        recorder = null
        waiting.clear()
    }

    override fun support(onResult: (SpeechSupport?) -> Unit) = onResult(SpeechSupport(online = recognized()).takeIf { it.all.isNotEmpty() })

    override fun download(language: String, onState: (DownloadState) -> Unit) = Unit

    override fun release() = stop()

    private inner class Session(private val request: SpeechRequest, private val onEvent: (SpeechEvent) -> Unit) {
        private val recognizer = SFSpeechRecognizer(locale = NSLocale(request.language))
        private val offline = recognizer.supportsOnDeviceRecognition
        private val audio = SFSpeechAudioBufferRecognitionRequest()
        private var task: SFSpeechRecognitionTask? = null
        private val opened = TimeSource.Monotonic.markNow()
        private val pace = if (offline) SpeechPace() else SpeechPace(longest = LONGEST_ONLINE_MS, answer = SpeechPace.ONLINE_ANSWER_MS)
        private val text = SpeechText()

        /** Until it was asked for the rest. What is said after that is none of its words. */
        var listens = true
            private set

        private fun now() = opened.elapsedNow().inWholeMilliseconds

        fun begin() {
            if (!recognizer.available) return end(SpeechEvent.Failed(if (offline) SpeechError.Other else SpeechError.Network))
            audio.shouldReportPartialResults = true
            audio.requiresOnDeviceRecognition = offline
            audio.taskHint = SFSpeechRecognitionTaskHintDictation
            if (!request.plain) {
                audio.addsPunctuation = true
                // The names of a person's files and projects stay on the phone: iOS only asked for the voice.
                if (offline) audio.contextualStrings = request.vocabulary.take(MOST_NAMES)
            }
            task = recognizer.recognitionTaskWithRequest(audio) { result, error -> if (session === this) answered(result, error) }
        }

        fun hear(buffer: AVAudioPCMBuffer) {
            audio.appendAudioPCMBuffer(buffer)
            onEvent(SpeechEvent.Level(rmsAsAndroid(buffer.loudness())))
            keepPace()
        }

        fun keepPace() {
            when (pace.next(now())) {
                SpeechPace.Next.Listen -> Unit
                SpeechPace.Next.AskForTheRest -> {
                    listens = false
                    audio.endAudio()
                }
                SpeechPace.Next.Silence -> end(SpeechEvent.Failed(SpeechError.Silence))
                SpeechPace.Next.Over -> end(SpeechEvent.Result(text.heard))
            }
        }

        private fun answered(result: SFSpeechRecognitionResult?, error: NSError?) {
            if (result == null) {
                if (error != null) end(SpeechEvent.Failed(speechError(error.domain, error.code)))
                return
            }
            val words = result.bestTranscription.formattedString.trim()
            if (words.isNotEmpty() && words != text.heard) pace.heard(now())
            text.next(words)?.let(onEvent)
            if (result.final) end(SpeechEvent.Result(words)) else onEvent(SpeechEvent.Partial(words))
        }

        /** Tells [last] and nothing after it. */
        fun end(last: SpeechEvent) {
            drop()
            onEvent(last)
        }

        fun drop() {
            if (session === this) session = null
            task?.cancel()
            task = null
        }
    }
}

/** The languages iOS recognizes, by the tags the app uses. */
private fun recognized(): Set<String> = SFSpeechRecognizer.supportedLocales().mapNotNullTo(HashSet()) { (it as? NSLocale)?.localeIdentifier?.replace('_', '-') }

/** When a session is over that iOS would leave open, and how long its last [answer] may take. All times are in milliseconds from its start. */
internal class SpeechPace(private val longest: Long = Long.MAX_VALUE, private val answer: Long = ANSWER_MS) {
    enum class Next {
        Listen,

        /** The person paused, or nothing came so far: the recognizer should say what it still has. */
        AskForTheRest,

        /** It was asked, and nobody had said a word. */
        Silence,

        /** It was asked, and no more words come. */
        Over,
    }

    private var heardAt: Long? = null
    private var askedAt: Long? = null

    /** Words came that were not there before. */
    fun heard(now: Long) {
        heardAt = now
    }

    fun next(now: Long): Next {
        val asked = askedAt
        val heard = heardAt
        return when {
            asked != null -> if (now - maxOf(asked, heard ?: 0) < answer) Next.Listen else if (heard == null) Next.Silence else Next.Over
            now >= longest || (if (heard == null) now >= SILENCE_MS else now - heard >= PAUSE_MS) -> Next.AskForTheRest.also { askedAt = now }
            else -> Next.Listen
        }
    }

    companion object {
        const val PAUSE_MS = 1_500L
        const val SILENCE_MS = 6_000L
        const val ANSWER_MS = 2_000L

        /** The words are still on their way to Apple and back. */
        const val ONLINE_ANSWER_MS = 5_000L
    }
}

/** The text of a session. iOS sends all of it every time. */
internal class SpeechText {
    var heard = ""
        private set

    /** Takes [words], and gives what stood there before them if they are a new sentence. */
    fun next(words: String): SpeechEvent.Segment? = heard.takeIf { startsAnew(it, words) }?.let { SpeechEvent.Segment(it) }.also { heard = words }
}

/**
 * After a pause iOS can begin its text again and forget what it had, without a word about it. A correction keeps
 * most of the text, so far fewer words that begin with others are a new sentence.
 */
internal fun startsAnew(before: String, now: String): Boolean {
    val had = before.split(' ')
    val has = now.split(' ')
    return now.isNotEmpty() && had.size >= 3 && has.size * 2 < had.size && !had.first().equals(has.first(), ignoreCase = true)
}

/** The codes are Apple's own and not in its documentation; each is what the system's log says with it. */
internal fun speechError(domain: String?, code: Long): SpeechError = when (domain) {
    NSURLErrorDomain -> SpeechError.Network
    "kAFAssistantErrorDomain" -> when (code) {
        1110L -> SpeechError.Silence
        203L -> SpeechError.Busy
        1101L, 1107L -> SpeechError.Disconnected
        1700L -> SpeechError.Permission
        102L -> SpeechError.NotInstalled
        else -> SpeechError.Other
    }
    "kLSRErrorDomain" -> if (code == 300L) SpeechError.NotInstalled else SpeechError.Other
    else -> SpeechError.Other
}

/** How loud it is, from the 0 of the loudest there is down. */
private fun AVAudioPCMBuffer.loudness(): Float {
    val samples = floatChannelData?.get(0) ?: return SILENT_DB
    val count = frameLength.toInt()
    if (count == 0) return SILENT_DB
    var sum = 0f
    for (i in 0 until count) samples[i].let { sum += it * it }
    return 20 * log10(sqrt(sum / count).coerceAtLeast(1e-6f))
}

private const val SILENT_DB = -120f

/** Between the -50 of a quiet room and the -14 of a voice close by. */
internal fun isVoice(db: Float): Boolean = db > -32f

/** Android's recognizer calls a quiet room -2 and a voice close by 10; here they are about -50 and -14. */
internal fun rmsAsAndroid(db: Float): Float = (db + 50f) / 3f - 2f
