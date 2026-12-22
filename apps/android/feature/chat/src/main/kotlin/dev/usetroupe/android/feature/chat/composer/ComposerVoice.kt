package dev.usetroupe.android.feature.chat.composer

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.coroutines.delay

/** How many bars the waveform draws. */
const val VOICE_BARS = 34

/** Dictation in the composer (chat spec v2 flow H), on the phone's own speech recognizer. */
@Immutable
sealed interface VoicePhase {
    /** The phone has no speech recognizer: the mic is hidden. */
    data object Unavailable : VoicePhase

    data object Idle : VoicePhase

    /**
     * The composer is a live waveform. [levels] are the latest input levels in 0..1, oldest first;
     * [text] the words heard so far; [ended] once the recognizer stopped on silence.
     */
    @Immutable
    data class Listening(val elapsedMs: Long = 0L, val levels: List<Float> = emptyList(), val text: String = "", val ended: Boolean = false) : VoicePhase

    /** The microphone permission was refused: a banner above the composer offers Allow. */
    data object Blocked : VoicePhase
}

/** The composer's dictation: the mic starts it, × cancels, Use hands back the words. Nothing sends. */
@Stable
interface VoiceInput {
    val phase: VoicePhase
    fun start()
    fun cancel()

    /** Ends dictation and returns what was heard; blank when nothing was. */
    fun use(): String
    fun allow()
}

/** A fixed [phase] with no recognizer behind it, for previews and screenshots. */
class StaticVoiceInput(override val phase: VoicePhase) : VoiceInput {
    override fun start() = Unit
    override fun cancel() = Unit
    override fun use(): String = (phase as? VoicePhase.Listening)?.text.orEmpty()
    override fun allow() = Unit
}

/** RMS dB from the recognizer (about -2..10) to a bar height in 0.08..1. */
fun voiceLevel(rmsDb: Float): Float = ((rmsDb + 2f) / 12f).coerceIn(0.08f, 1f)

/** `m:ss` since dictation started. */
fun voiceClock(elapsedMs: Long): String {
    val s = (elapsedMs / 1000).coerceAtLeast(0)
    return "${s / 60}:${(s % 60).toString().padStart(2, '0')}"
}

/** The [VOICE_BARS] bar heights the waveform draws: the newest levels, padded at the start. */
fun voiceBars(levels: List<Float>): List<Float> {
    val tail = levels.takeLast(VOICE_BARS)
    return List(VOICE_BARS - tail.size) { 0.08f } + tail
}

/** The phone's [SpeechRecognizer], asking for the microphone on first use. */
@Composable
fun rememberVoiceInput(): VoiceInput {
    val context = LocalContext.current
    val voice = remember(context) { SpeechVoiceInput(context) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) voice.begin() else voice.block()
    }
    voice.requestPermission = { permission.launch(Manifest.permission.RECORD_AUDIO) }
    DisposableEffect(voice) { onDispose { voice.release() } }
    val listening = voice.phase is VoicePhase.Listening
    LaunchedEffect(listening) {
        while (listening) {
            voice.tick()
            delay(250)
        }
    }
    return voice
}

private class SpeechVoiceInput(private val context: Context) : VoiceInput {
    override var phase: VoicePhase by mutableStateOf(
        if (SpeechRecognizer.isRecognitionAvailable(context)) VoicePhase.Idle else VoicePhase.Unavailable,
    )
        private set

    var requestPermission: () -> Unit = {}
    private var recognizer: SpeechRecognizer? = null
    private var startedAtMs = 0L

    private val granted: Boolean
        get() = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    override fun start() {
        if (phase == VoicePhase.Unavailable || phase is VoicePhase.Listening) return
        if (granted) begin() else requestPermission()
    }

    fun begin() {
        val r = recognizer ?: SpeechRecognizer.createSpeechRecognizer(context).also {
            it.setRecognitionListener(listener)
            recognizer = it
        }
        startedAtMs = SystemClock.elapsedRealtime()
        phase = VoicePhase.Listening()
        r.startListening(
            Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
                .putExtra(RecognizerIntent.EXTRA_CALLING_PACKAGE, context.packageName),
        )
    }

    fun tick() = listening { it.copy(elapsedMs = SystemClock.elapsedRealtime() - startedAtMs) }

    fun block() {
        phase = VoicePhase.Blocked
    }

    override fun cancel() {
        recognizer?.cancel()
        if (phase is VoicePhase.Listening) phase = VoicePhase.Idle
    }

    override fun use(): String {
        val text = (phase as? VoicePhase.Listening)?.text.orEmpty()
        cancel()
        return text
    }

    /** A refusal the system will no longer ask about goes to the app's settings page instead. */
    override fun allow() {
        if (granted) {
            phase = VoicePhase.Idle
            return
        }
        val activity = context.findActivity()
        if (activity == null || activity.shouldShowRequestPermissionRationale(Manifest.permission.RECORD_AUDIO)) {
            requestPermission()
        } else {
            context.startActivity(
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }

    fun release() {
        recognizer?.destroy()
        recognizer = null
    }

    private fun listening(update: (VoicePhase.Listening) -> VoicePhase) {
        (phase as? VoicePhase.Listening)?.let { phase = update(it) }
    }

    private fun heard(results: Bundle?): String? =
        results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.takeIf { it.isNotBlank() }

    private val listener = object : RecognitionListener {
        override fun onReadyForSpeech(params: Bundle?) = Unit
        override fun onBeginningOfSpeech() = Unit
        override fun onRmsChanged(rmsdB: Float) = listening { it.copy(levels = (it.levels + voiceLevel(rmsdB)).takeLast(VOICE_BARS)) }
        override fun onBufferReceived(buffer: ByteArray?) = Unit
        override fun onEndOfSpeech() = Unit
        override fun onPartialResults(partialResults: Bundle?) = listening { l -> heard(partialResults)?.let { l.copy(text = it) } ?: l }
        override fun onResults(results: Bundle?) = listening { l -> l.copy(text = heard(results) ?: l.text, ended = true) }
        override fun onEvent(eventType: Int, params: Bundle?) = Unit
        override fun onError(error: Int) {
            if (error == SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS) {
                phase = VoicePhase.Blocked
                return
            }
            listening { l -> if (l.text.isBlank()) VoicePhase.Idle else l.copy(ended = true) }
        }
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/**
 * H1, the input row while dictating: the live waveform (2.5dp bars, gap 2, 32dp tall, in
 * `foreground`), then the `m:ss` timer in muted tabular figures.
 */
@Composable
internal fun VoiceWaveRow(listening: VoicePhase.Listening) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 14.dp, top = 13.dp, bottom = 2.dp).height(32.dp).testTag("voice-wave"),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.CenterVertically) {
            voiceBars(listening.levels).forEach { level ->
                Box(Modifier.width(2.5.dp).height((28 * level).dp).background(colors.foreground, RoundedCornerShape(2.dp)))
            }
        }
        Text(
            voiceClock(listening.elapsedMs),
            style = TroupeTheme.typography.numeric.copy(fontSize = 15.sp, lineHeight = 20.sp),
            color = colors.mutedForeground,
        )
    }
}

/**
 * H1, the toolbar while dictating: × on the left, `Listening…` in muted ink, then the blue
 * `Use` (`.vbtn`, 36dp, radius 18, the emboss) in the send slot.
 */
@Composable
internal fun VoiceToolbar(listening: VoicePhase.Listening, onCancel: () -> Unit, onUse: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 6.dp, top = 4.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ToolbarIconButton(icon = TroupeIcons.X, contentDescription = "Cancel dictation", onClick = onCancel, modifier = Modifier.testTag("voice-cancel"))
        Spacer(Modifier.weight(1f))
        Text(
            if (listening.ended) "Done" else "Listening\u2026",
            style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.padding(end = 6.dp).semantics { liveRegion = LiveRegionMode.Polite },
        )
        ComposerButton(
            onClick = onUse,
            style = ComposerButtonStyle.Primary,
            height = 36.dp,
            horizontalPadding = 14.dp,
            shape = CircleShape,
            contentDescription = "Use dictated text",
            modifier = Modifier.testTag("voice-use"),
        ) {
            Text("Use", style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp), fontWeight = FontWeight.Medium, maxLines = 1)
        }
    }
}

/** H3: the microphone was refused. A warning banner above the composer with Allow. */
@Composable
internal fun MicBlockedBanner(onAllow: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(14.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 4.dp)
            .background(colors.warning.copy(alpha = 0.10f), shape)
            .border(TroupeHairline.Thin, colors.warning.copy(alpha = 0.30f), shape)
            .padding(horizontal = 12.dp, vertical = 10.dp)
            .testTag("voice-blocked"),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(ComposerGlyphs.MicOff, contentDescription = null, tint = colors.warning, modifier = Modifier.size(18.dp))
        Text(
            "Troupe needs the microphone to dictate.",
            style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 19.sp),
            color = colors.foreground,
            modifier = Modifier.weight(1f),
        )
        ComposerButton(
            onClick = onAllow,
            style = ComposerButtonStyle.Secondary,
            height = 32.dp,
            horizontalPadding = 12.dp,
            shape = ControlShape,
            modifier = Modifier.testTag("voice-allow"),
        ) { ButtonLabel("Allow") }
    }
}
