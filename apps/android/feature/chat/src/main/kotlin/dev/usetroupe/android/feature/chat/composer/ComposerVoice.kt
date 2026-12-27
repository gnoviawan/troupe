package dev.usetroupe.android.feature.chat.composer

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.SystemClock
import android.provider.Settings
import android.speech.SpeechRecognizer
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.usetroupe.android.core.data.session.DictationSettings
import dev.usetroupe.android.core.data.session.InMemoryDictationSettings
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
     * [text] the words settled so far and [partial] those the recognizer may still change. With a
     * [problem] the microphone is off and the row says why; the words stay.
     */
    @Immutable
    data class Listening(
        val elapsedMs: Long = 0L,
        val levels: List<Float> = emptyList(),
        val text: String = "",
        val partial: String = "",
        val problem: VoiceProblem? = null,
    ) : VoicePhase {
        val words: String get() = joinWords(text, partial)
    }

    /** The microphone permission was refused: a banner above the composer offers Allow. */
    data object Blocked : VoicePhase
}

/** Why dictation stopped by itself. */
enum class VoiceProblem { NoSpeech, NotInstalled, NotSupported, Offline, Busy, Microphone, NotAllowed, Paused, Stopped }

/**
 * The composer's dictation: the mic starts it, it listens across pauses until × cancels or Use
 * hands back the words. Nothing sends.
 */
@Stable
interface VoiceInput {
    val phase: VoicePhase
    val languages: VoiceLanguages
    fun start()
    fun cancel()

    /** Ends dictation and returns what was heard; blank when nothing was. */
    fun use(): String

    /** Asks for the microphone again after a refusal; words already heard stay. */
    fun allow()

    /** Listens again after a [VoiceProblem]. */
    fun retry()

    /** Brings [languages] up to date for the language sheet. */
    fun showLanguages()

    /** Remembers [tag] and, while dictating, goes on in it with the words so far. */
    fun pick(tag: String)
    fun download(tag: String)
}

/** A fixed [phase] with no recognizer behind it, for previews and screenshots. */
class StaticVoiceInput(override val phase: VoicePhase, override val languages: VoiceLanguages = VoiceLanguages()) : VoiceInput {
    override fun start() = Unit
    override fun cancel() = Unit
    override fun use(): String = (phase as? VoicePhase.Listening)?.words.orEmpty()
    override fun allow() = Unit
    override fun retry() = Unit
    override fun showLanguages() = Unit
    override fun pick(tag: String) = Unit
    override fun download(tag: String) = Unit
}

/** Where the picked dictation language is kept; the app provides the stored one. */
val LocalDictationSettings = staticCompositionLocalOf<DictationSettings> { InMemoryDictationSettings() }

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

/**
 * Dictation on the phone's [SpeechRecognizer], asking for the microphone on first use.
 * [vocabulary] is read when a session opens: the names this chat is likely to mention.
 */
@Composable
fun rememberVoiceInput(vocabulary: () -> List<String> = { emptyList() }): VoiceInput {
    val context = LocalContext.current
    val settings = LocalDictationSettings.current
    val scope = rememberCoroutineScope()
    val microphone = remember(context) { ContextMicrophone(context) }
    val voice = remember(context, settings) {
        DictationController(
            engine = if (SpeechRecognizer.isRecognitionAvailable(context)) AndroidSpeechEngine(context) else null,
            microphone = microphone,
            settings = settings,
            phone = { phoneLanguages(context) },
            scope = scope,
            clock = SystemClock::elapsedRealtime,
        )
    }
    SideEffect { voice.vocabulary = vocabulary }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission(), voice::onMicrophone)
    microphone.request = { permission.launch(Manifest.permission.RECORD_AUDIO) }
    DisposableEffect(voice) { onDispose(voice::release) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { voice.pause() }
    val running = (voice.phase as? VoicePhase.Listening)?.let { it.problem == null } == true
    val view = LocalView.current
    // Talking touches nothing, so the screen would time out and end the dictation.
    DisposableEffect(view, running) {
        view.keepScreenOn = running
        onDispose { view.keepScreenOn = false }
    }
    LaunchedEffect(running) {
        while (running) {
            voice.tick()
            delay(250)
        }
    }
    return voice
}

private class ContextMicrophone(private val context: Context) : Microphone {
    var request: () -> Unit = {}

    override val granted: Boolean
        get() = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    override fun ask() = request()

    override fun askAgain() {
        val activity = context.findActivity()
        if (activity == null || activity.shouldShowRequestPermissionRationale(Manifest.permission.RECORD_AUDIO)) {
            request()
        } else {
            context.startActivity(
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/**
 * H1, the composer card while dictating: the words so far where the field was, the waveform (or
 * what went wrong), then the toolbar. [onWords] gets what Use hands back, when there is any.
 */
@Composable
internal fun DictationCard(voice: VoiceInput, listening: VoicePhase.Listening, onWords: (String) -> Unit) {
    var choosing by rememberSaveable { mutableStateOf(false) }
    ComposerCard(
        input = {
            Column(Modifier.fillMaxWidth()) {
                if (listening.words.isNotEmpty()) DictatedWords(listening)
                val problem = listening.problem
                if (problem == null) {
                    VoiceWaveRow(listening)
                } else {
                    VoiceProblemRow(problem, voice.languages) { action ->
                        when (action) {
                            ProblemAction.Retry -> voice.retry()
                            ProblemAction.Download -> voice.download(voice.languages.current)
                            ProblemAction.ChangeLanguage -> choosing = true
                            ProblemAction.Allow -> voice.allow()
                        }
                    }
                }
                DictationLanguageSheet(voice, visible = choosing, onDismiss = { choosing = false })
            }
        },
    ) {
        VoiceToolbar(
            listening = listening,
            languages = voice.languages,
            onLanguage = { choosing = true },
            onCancel = voice::cancel,
            onUse = { voice.use().takeIf { it.isNotBlank() }?.let(onWords) },
        )
    }
}

/** The dictated words in the field's place and type, the newest line in view; the ones that may still change are muted. */
@Composable
private fun ColumnScope.DictatedWords(listening: VoicePhase.Listening) {
    val colors = TroupeTheme.colors
    val scroll = rememberScrollState()
    LaunchedEffect(scroll.maxValue) { scroll.scrollTo(scroll.maxValue) }
    Text(
        buildAnnotatedString {
            append(listening.words)
            addStyle(SpanStyle(color = colors.mutedForeground), listening.text.length.coerceAtMost(length), length)
        },
        style = TroupeTheme.typography.field.copy(lineHeight = 26.sp),
        color = colors.foreground,
        modifier = Modifier
            .weight(1f, fill = false)
            .leastHeight()
            .fillMaxWidth()
            .padding(start = 16.dp, end = 14.dp, top = 13.dp)
            .heightIn(max = 120.dp)
            .verticalScroll(scroll)
            .testTag("voice-words"),
    )
}

/**
 * The live waveform (2.5dp bars, gap 2, 32dp tall, in `foreground`), then the `m:ss` timer in
 * muted tabular figures.
 */
@Composable
private fun VoiceWaveRow(listening: VoicePhase.Listening) {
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

internal enum class ProblemAction(val label: String) { Retry("Try again"), Download("Download"), ChangeLanguage("Change language"), Allow("Allow") }

private const val MICROPHONE_REFUSED = "Troupe needs the microphone to dictate."

/** What the row says about [problem] and the one thing to do about it, if anything. */
internal fun problemCopy(problem: VoiceProblem, languages: VoiceLanguages): Pair<String, ProblemAction?> {
    val language = languageName(languages.current)
    val download = languages.download?.takeIf { it.language == languages.current }?.state
    return when (problem) {
        VoiceProblem.NoSpeech -> "No speech heard." to ProblemAction.Retry
        VoiceProblem.NotInstalled -> when (download) {
            is DownloadState.Running -> "Downloading $language, ${download.percent}%." to null
            DownloadState.Scheduled -> "Your phone is getting $language ready." to ProblemAction.Retry
            DownloadState.Failed -> "$language did not download." to ProblemAction.Download
            DownloadState.Done -> "$language is ready." to ProblemAction.Retry
            null ->
                "$language is not on this phone yet." to
                    if (languages.current in languages.downloadable) ProblemAction.Download else ProblemAction.ChangeLanguage
        }
        VoiceProblem.NotSupported -> "This phone cannot recognize $language." to ProblemAction.ChangeLanguage
        VoiceProblem.Offline -> "No network, and $language needs one." to ProblemAction.Retry
        VoiceProblem.Busy -> "The speech recognizer is busy." to ProblemAction.Retry
        VoiceProblem.Microphone -> "The microphone did not record." to ProblemAction.Retry
        VoiceProblem.NotAllowed -> MICROPHONE_REFUSED to ProblemAction.Allow
        VoiceProblem.Paused -> "Dictation paused." to ProblemAction.Retry
        VoiceProblem.Stopped -> "The speech recognizer stopped." to ProblemAction.Retry
    }
}

/** The waveform's place once dictation stopped by itself: what happened and what to do about it. */
@Composable
private fun VoiceProblemRow(problem: VoiceProblem, languages: VoiceLanguages, onAction: (ProblemAction) -> Unit) {
    val (message, action) = problemCopy(problem, languages)
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 13.dp, bottom = 2.dp).heightIn(min = 32.dp).testTag("voice-problem"),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            message,
            style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 19.sp),
            color = TroupeTheme.colors.foreground,
            modifier = Modifier
                .weight(1f)
                .leastHeight(32.dp)
                .verticalScroll(rememberScrollState())
                .semantics { liveRegion = LiveRegionMode.Polite },
        )
        if (action != null) {
            ComposerButton(
                onClick = { onAction(action) },
                style = ComposerButtonStyle.Secondary,
                height = 32.dp,
                horizontalPadding = 12.dp,
                shape = ControlShape,
                modifier = Modifier.testTag("voice-action"),
            ) { ButtonLabel(action.label) }
        }
    }
}

/**
 * H1, the toolbar while dictating: × and the language on the left, `Listening…` in muted ink, then
 * the blue `Use` (`.vbtn`, 36dp, radius 18, the emboss) in the send slot.
 */
@Composable
private fun VoiceToolbar(
    listening: VoicePhase.Listening,
    languages: VoiceLanguages,
    onLanguage: () -> Unit,
    onCancel: () -> Unit,
    onUse: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 6.dp, top = 4.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ToolbarIconButton(icon = TroupeIcons.X, contentDescription = "Cancel dictation", onClick = onCancel, modifier = Modifier.testTag("voice-cancel"))
        ChipFrame(
            description = "Dictation language, ${languageName(languages.current)}",
            enabled = true,
            onClick = onLanguage,
            modifier = Modifier.testTag("voice-language"),
            height = 32.dp,
        ) {
            Text(
                languageCode(languages.current),
                style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
                color = TroupeTheme.colors.secondaryForeground,
                maxLines = 1,
            )
            Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(14.dp))
        }
        Spacer(Modifier.weight(1f))
        if (listening.problem == null) {
            Text(
                "Listening\u2026",
                style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
                color = TroupeTheme.colors.mutedForeground,
                maxLines = 1,
                modifier = Modifier.padding(end = 6.dp).semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        ComposerButton(
            onClick = onUse,
            style = ComposerButtonStyle.Primary,
            height = 36.dp,
            horizontalPadding = 14.dp,
            shape = CircleShape,
            enabled = listening.problem == null || listening.words.isNotEmpty(),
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
            MICROPHONE_REFUSED,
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
