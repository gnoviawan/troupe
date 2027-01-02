package dev.usetroupe.android.feature.chat.composer

import android.annotation.SuppressLint
import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.speech.ModelDownloadListener
import android.speech.RecognitionListener
import android.speech.RecognitionSupport
import android.speech.RecognitionSupportCallback
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.annotation.RequiresApi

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

    /** Opens a session; one still open is dropped, and nothing more comes from it. */
    fun start(request: SpeechRequest, onEvent: (SpeechEvent) -> Unit)

    fun stop()

    /** Null when the recognizer does not say. */
    fun support(onResult: (SpeechSupport?) -> Unit)

    fun download(language: String, onState: (DownloadState) -> Unit)

    fun release()
}

/** How long a silence ends a segmented session; it is opened again, so this only sets how often. */
private const val SESSION_SILENCE_MS = 10_000

/**
 * [SpeechRequest] as the recognizer's intent. Android 13 adds unspoken punctuation, biasing and
 * segmented sessions, which stay open across pauses; Android 14 adds language switching. The
 * recognizer is free to ignore any of them.
 */
@SuppressLint("InlinedApi") // The extras are strings; `sdk` guards them, and is a parameter for the tests.
internal fun SpeechRequest.toIntent(packageName: String, sdk: Int = Build.VERSION.SDK_INT): Intent {
    val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
        .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        .putExtra(RecognizerIntent.EXTRA_CALLING_PACKAGE, packageName)
        .putExtra(RecognizerIntent.EXTRA_LANGUAGE, language)
    if (offline) intent.putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
    if (plain) return intent
    if (sdk >= Build.VERSION_CODES.TIRAMISU) {
        intent
            .putExtra(RecognizerIntent.EXTRA_ENABLE_FORMATTING, RecognizerIntent.FORMATTING_OPTIMIZE_QUALITY)
            .putExtra(RecognizerIntent.EXTRA_HIDE_PARTIAL_TRAILING_PUNCTUATION, true)
            .putExtra(RecognizerIntent.EXTRA_SEGMENTED_SESSION, RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS)
            .putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, SESSION_SILENCE_MS)
        if (vocabulary.isNotEmpty()) intent.putStringArrayListExtra(RecognizerIntent.EXTRA_BIASING_STRINGS, ArrayList(vocabulary))
    }
    if (sdk >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE && mixWith.isNotEmpty()) {
        val allowed = ArrayList(listOf(language) + mixWith)
        intent
            .putExtra(RecognizerIntent.EXTRA_ENABLE_LANGUAGE_DETECTION, true)
            .putStringArrayListExtra(RecognizerIntent.EXTRA_LANGUAGE_DETECTION_ALLOWED_LANGUAGES, allowed)
            .putExtra(RecognizerIntent.EXTRA_ENABLE_LANGUAGE_SWITCH, RecognizerIntent.LANGUAGE_SWITCH_BALANCED)
            .putStringArrayListExtra(RecognizerIntent.EXTRA_LANGUAGE_SWITCH_ALLOWED_LANGUAGES, allowed)
    }
    return intent
}

internal fun speechError(code: Int): SpeechError = when (code) {
    SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> SpeechError.Silence
    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT -> SpeechError.Network
    SpeechRecognizer.ERROR_RECOGNIZER_BUSY, SpeechRecognizer.ERROR_TOO_MANY_REQUESTS -> SpeechError.Busy
    SpeechRecognizer.ERROR_SERVER_DISCONNECTED -> SpeechError.Disconnected
    SpeechRecognizer.ERROR_AUDIO -> SpeechError.Microphone
    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> SpeechError.Permission
    SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE -> SpeechError.NotInstalled
    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED -> SpeechError.NotSupported
    else -> SpeechError.Other
}

/**
 * [SpeechEngine] on the phone's default [SpeechRecognizer]. The default service may use the network
 * or the phone, whichever the recognizer prefers; the on-device recognizer only knows languages
 * whose pack is installed, so it would refuse Indonesian on most phones. With no network a session
 * asks for the installed pack instead ([SpeechRequest.offline]).
 */
internal class AndroidSpeechEngine(private val context: Context) : SpeechEngine {
    private var recognizer: SpeechRecognizer? = null
    private var listening = false

    /** Recognizers answering a support or download question, apart from the one that listens. */
    private val asking = mutableSetOf<SpeechRecognizer>()

    override val canMix: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE
    override val canDownload: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU

    override fun start(request: SpeechRequest, onEvent: (SpeechEvent) -> Unit) {
        // One listener serves every command of a recognizer, so an open session's late words would
        // reach the next one. Only a finished session's recognizer is used again.
        if (listening) stop()
        val current = recognizer ?: SpeechRecognizer.createSpeechRecognizer(context).also { recognizer = it }
        listening = true
        current.setRecognitionListener(
            listener { event ->
                when (event) {
                    is SpeechEvent.Failed -> if (event.error == SpeechError.Silence) listening = false else stop()
                    is SpeechEvent.Result, SpeechEvent.SessionEnd -> listening = false
                    is SpeechEvent.Level, is SpeechEvent.Partial, is SpeechEvent.Segment -> Unit
                }
                onEvent(event)
            },
        )
        current.startListening(request.toIntent(context.packageName))
    }

    override fun stop() {
        recognizer?.destroy()
        recognizer = null
        listening = false
    }

    override fun support(onResult: (SpeechSupport?) -> Unit) {
        if (canDownload) checkSupport(onResult) else askLanguageDetails(onResult)
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun checkSupport(onResult: (SpeechSupport?) -> Unit) {
        val asked = ask()
        asked.checkRecognitionSupport(
            Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM),
            context.mainExecutor,
            object : RecognitionSupportCallback {
                override fun onSupportResult(support: RecognitionSupport) {
                    answered(asked)
                    onResult(
                        SpeechSupport(
                            installed = support.installedOnDeviceLanguages.toSet(),
                            online = support.onlineLanguages.toSet(),
                            downloadable = (support.supportedOnDeviceLanguages + support.pendingOnDeviceLanguages).toSet(),
                        ).orNull(),
                    )
                }

                override fun onError(error: Int) {
                    answered(asked)
                    askLanguageDetails(onResult)
                }
            },
        )
    }

    /** The older question, a broadcast to the app behind voice search. It does not say what needs a network. */
    private fun askLanguageDetails(onResult: (SpeechSupport?) -> Unit) {
        val question = RecognizerIntent.getVoiceDetailsIntent(context) ?: return onResult(null)
        val answer = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val languages = getResultExtras(true).getStringArrayList(RecognizerIntent.EXTRA_SUPPORTED_LANGUAGES)
                onResult(SpeechSupport(online = languages.orEmpty().toSet()).orNull())
            }
        }
        context.sendOrderedBroadcast(question, null, answer, null, Activity.RESULT_OK, null, null)
    }

    private fun SpeechSupport.orNull(): SpeechSupport? = takeIf { it.all.isNotEmpty() }

    override fun download(language: String, onState: (DownloadState) -> Unit) {
        if (!canDownload) return
        val asked = ask()
        val intent = SpeechRequest(language, plain = true).toIntent(context.packageName)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val listener = downloadListener(
                onState = { state ->
                    if (state !is DownloadState.Running) answered(asked)
                    onState(state)
                },
                unheard = { downloadUnheard(asked, intent, onState) },
            )
            asked.triggerModelDownload(intent, context.mainExecutor, listener)
        } else {
            downloadUnheard(asked, intent, onState)
        }
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun downloadUnheard(asked: SpeechRecognizer, intent: Intent, onState: (DownloadState) -> Unit) {
        asked.triggerModelDownload(intent)
        onState(DownloadState.Scheduled)
    }

    private fun ask(): SpeechRecognizer = SpeechRecognizer.createSpeechRecognizer(context).also { asking += it }

    private fun answered(recognizer: SpeechRecognizer) {
        if (asking.remove(recognizer)) recognizer.destroy()
    }

    override fun release() {
        stop()
        asking.toList().forEach(::answered)
    }

    private fun listener(send: (SpeechEvent) -> Unit) = object : RecognitionListener {
        override fun onReadyForSpeech(params: Bundle?) = Unit
        override fun onBeginningOfSpeech() = Unit
        override fun onRmsChanged(rmsdB: Float) = send(SpeechEvent.Level(rmsdB))
        override fun onBufferReceived(buffer: ByteArray?) = Unit
        override fun onEndOfSpeech() = Unit
        override fun onPartialResults(partialResults: Bundle?) = send(SpeechEvent.Partial(best(partialResults)))
        override fun onSegmentResults(segmentResults: Bundle) = send(SpeechEvent.Segment(best(segmentResults)))
        override fun onResults(results: Bundle?) = send(SpeechEvent.Result(best(results)))
        override fun onEndOfSegmentedSession() = send(SpeechEvent.SessionEnd)
        override fun onError(error: Int) = send(SpeechEvent.Failed(speechError(error)))
        override fun onEvent(eventType: Int, params: Bundle?) = Unit

        private fun best(results: Bundle?): String =
            results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.trim().orEmpty()
    }
}

/** Download news as [DownloadState]s. [unheard] asks a recognizer that downloads but does not report on it. */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
internal fun downloadListener(onState: (DownloadState) -> Unit, unheard: () -> Unit) = object : ModelDownloadListener {
    override fun onProgress(completedPercent: Int) = onState(DownloadState.Running(completedPercent))
    override fun onScheduled() = onState(DownloadState.Scheduled)
    override fun onSuccess() = onState(DownloadState.Done)
    override fun onError(error: Int) =
        if (error == SpeechRecognizer.ERROR_CANNOT_LISTEN_TO_DOWNLOAD_EVENTS) unheard() else onState(DownloadState.Failed)
}
