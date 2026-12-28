package dev.usetroupe.android.feature.chat.composer

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.sent
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.raised
import dev.usetroupe.android.feature.chat.transcript.media.AttachmentPreviewHost
import dev.usetroupe.android.feature.chat.transcript.media.previewOf

/** What [Composer] draws. Chat, New chat and Home each map their own state onto it. */
@Immutable
internal data class ComposerCardState(
    val draft: ComposerDraft,
    val picker: ModelPickerState,
    val assist: ComposerAssist,
    val menu: InlineMenu?,
    val placeholder: String,
    /** The input's spoken name: "Message" or "Start a task". */
    val inputLabel: String,
    val sendMode: SendMode,
    /** Send's spoken name; a screen with no chat yet says "Start chat". */
    val sendLabel: String = sendMode.label,
    val enabled: Boolean = true,
    /** The draft can go into the running turn, so Steer stands beside Send. */
    val canSteer: Boolean = false,
    /** A chat's context window, drawn round the agent's logo. */
    val context: ContextMeter? = null,
)

/** What a tap or a keystroke on [Composer] asks for; each screen maps it onto its own event. */
internal sealed interface ComposerCardEvent {
    data class DraftChanged(val draft: ComposerDraft) : ComposerCardEvent

    /** Send, or Queue while a turn runs. */
    data object Submit : ComposerCardEvent
    data object Steer : ComposerCardEvent
    data object Stop : ComposerCardEvent
    data object OpenAdd : ComposerCardEvent
    data class Assist(val event: AssistEvent) : ComposerCardEvent
    data class Picker(val event: ModelPickerEvent) : ComposerCardEvent
}

/**
 * The one composer. At rest it is a line: `+`, the placeholder or the first words of the draft, the
 * microphone. A tap opens it with the keyboard ([ComposerOpening]): where the chat goes, the picked
 * files, the draft, and the model, mode and Send around it. Back, a tap on the page and the keyboard
 * leaving close it, and the draft stays. Chat and Home both render this, so they cannot drift; what
 * differs comes in through [state] and the slots.
 *
 * On a short screen the card keeps its place and the rest gives way ([ComposerStack]). While
 * dictating it shows the words as they come and the waveform; a refused microphone puts a banner
 * above it.
 *
 * @param above over the menu: a chat's decision cards and queue, the most important first
 * @param dock attached to the card's top edge: a chat's work strip
 * @param band the card's first rows, in the line too: a notice, the edit label, a launch banner
 * @param context over the draft of the open card: where a new chat goes
 */
@Composable
internal fun Composer(
    state: ComposerCardState,
    onEvent: (ComposerCardEvent) -> Unit,
    voice: VoiceInput,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    focusRequester: FocusRequester = remember { FocusRequester() },
    opening: ComposerOpening = rememberComposerOpening(),
    above: @Composable () -> Unit = {},
    dock: @Composable () -> Unit = {},
    band: (@Composable ColumnScope.() -> Unit)? = null,
    context: (@Composable () -> Unit)? = null,
) {
    val onAssist: (AssistEvent) -> Unit = { onEvent(ComposerCardEvent.Assist(it)) }
    val onPicker: (ModelPickerEvent) -> Unit = { onEvent(ComposerCardEvent.Picker(it)) }
    val listening = voice.phase as? VoicePhase.Listening
    BackHandler(enabled = opening.isOpen) { opening.close() }
    OpensByItself(opening, state, listening != null)
    val menu = state.menu.takeIf { opening.isOpen }
    Layout(
        contents = listOf(
            above,
            { if (menu != null) Box(with(opening) { Modifier.composerPart("menu") }) { InlineMenuPanel(menu, state.assist, onAssist, onPicker) } },
            { if (voice.phase == VoicePhase.Blocked) Box(with(opening) { Modifier.composerPart("banner") }) { MicBlockedBanner(onAllow = voice::allow) } },
            dock,
            { ComposerCard(state, onEvent, voice, listening, editor, focusRequester, opening, band, context) },
        ),
        modifier = modifier.fillMaxWidth(),
        measurePolicy = ComposerStack,
    )
}

/** Dictation, a picked file and a refused one are in the open card only, so they open it. The files of a draft that comes back do not. */
@Composable
private fun OpensByItself(opening: ComposerOpening, state: ComposerCardState, listening: Boolean) {
    LaunchedEffect(listening) { if (listening) opening.open() }
    val files = state.draft.attachments.size
    val seen = remember { mutableIntStateOf(files) }
    LaunchedEffect(files) {
        if (files > seen.intValue && !state.assist.local.untouched) opening.open()
        seen.intValue = files
    }
    val refused = state.assist.local.notice
    LaunchedEffect(refused) { if (refused != null) opening.open() }
}

@Composable
private fun ComposerCard(
    state: ComposerCardState,
    onEvent: (ComposerCardEvent) -> Unit,
    voice: VoiceInput,
    listening: VoicePhase.Listening?,
    editor: ComposerEditor,
    focusRequester: FocusRequester,
    opening: ComposerOpening,
    band: (@Composable ColumnScope.() -> Unit)?,
    context: (@Composable () -> Unit)?,
) {
    val shown = rememberOpenParts(opening)
    val style = TroupeTheme.typography.field
    val submit = { onEvent(ComposerCardEvent.Submit) }
    val use = { voice.use().takeIf { it.isNotBlank() }?.let { onEvent(ComposerCardEvent.DraftChanged(state.draft.insertDictation(it))) } }
    var refocus by remember { mutableStateOf(false) }
    LaunchedEffect(listening == null, refocus) {
        // The field is back once dictation has ended, with the words in it.
        if (listening == null && refocus) {
            refocus = false
            runCatching { focusRequester.requestFocus() }
        }
    }
    var choosingLanguage by rememberSaveable { mutableStateOf(false) }
    val sendInLine = listening != null || state.sendMode != SendMode.SendDisabled
    val parts = ComposerCardParts(
        band = { if (band != null) Column(content = band) },
        context = { if (context != null) shown.Part { context() } },
        files = {
            if (state.draft.attachments.isNotEmpty() || state.assist.local.notice != null) {
                shown.Part { AttachmentStrip(state.draft.attachments, state.assist.local.notice, state.enabled) { onEvent(ComposerCardEvent.Assist(it)) } }
            }
        },
        text = {
            if (listening != null) DictatedWords(listening) else ComposerField(state, onEvent, editor, focusRequester, opening)
        },
        note = { listening?.problem?.let { VoiceProblemRow(it, voice, onLanguage = { choosingLanguage = true }) } },
        add = {
            if (listening != null) {
                ToolButton(TroupeIcons.X, "Cancel dictation", "voice-cancel", iconSize = 21.dp) {
                    voice.cancel()
                    opening.close()
                }
            } else {
                ToolButton(TroupeIcons.Plus, "Add to chat", "composer-add") { onEvent(ComposerCardEvent.OpenAdd) }
            }
        },
        count = { if (state.draft.attachments.isNotEmpty()) FilesCount(state.draft.attachments) },
        chips = {
            when {
                listening != null -> shown.Part { VoiceTools(listening, voice.languages, onLanguage = { choosingLanguage = true }) }
                // Steer needs the room, and the words are for the turn that runs on this model already.
                !(state.canSteer && state.sendMode == SendMode.Queue) ->
                    shown.Part { ModelAndMode(state.picker, state.context) { onEvent(ComposerCardEvent.Picker(it)) } }
            }
        },
        more = {
            if (listening == null && state.sendMode == SendMode.Queue) {
                Row(horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (state.canSteer && shown.visible) shown.Part { SteerButton { onEvent(ComposerCardEvent.Steer) } }
                    StopButton { onEvent(ComposerCardEvent.Stop) }
                }
            }
        },
        microphone = { if (listening == null && voice.phase != VoicePhase.Unavailable) MicButton(state.enabled, voice::start) },
        send = {
            when {
                listening != null -> UseWordsButton(enabled = listening.problem == null || listening.words.isNotEmpty()) {
                    refocus = true
                    use()
                }
                state.sendMode == SendMode.Stop -> StopButton { onEvent(ComposerCardEvent.Stop) }
                state.sendMode == SendMode.SendDisabled -> shown.Part { SendButton(state.sendMode, submit, state.sendLabel) }
                else -> SendButton(state.sendMode, submit, state.sendLabel)
            }
        },
    )
    val typing = state.enabled && listening == null
    Box(Modifier.fillMaxWidth()) {
        ComposerCardLayout(
            parts = parts,
            style = style,
            progress = { opening.progress },
            sendInLine = sendInLine,
            modifier = with(opening) { Modifier.composerPart("card") }
                .fillMaxWidth()
                .raised(TroupeRadii.DockShape)
                // Anywhere on the card is the field. Not a button for a screen reader, which has the field itself.
                .pointerInput(typing, focusRequester) { if (typing) detectTapGestures { focusRequester.requestFocus() } },
        )
        DictationLanguageSheet(voice, visible = choosingLanguage, onDismiss = { choosingLanguage = false })
    }
}

/** What only the open card has. It comes in where it stands once the card has started to grow, and is gone before the card is small again. */
@Stable
private class OpenParts(private val alpha: State<Float>, visible: State<Boolean>) {
    val visible by visible

    @Composable
    fun Part(content: @Composable () -> Unit) {
        if (visible) Box(Modifier.graphicsLayer { this.alpha = this@OpenParts.alpha.value }, propagateMinConstraints = true) { content() }
    }
}

@Composable
private fun rememberOpenParts(opening: ComposerOpening): OpenParts {
    val open = opening.isOpen
    val spec: AnimationSpec<Float> = when {
        TroupeTheme.reducedMotion -> snap()
        open -> tween(TroupeDurations.PART_IN, delayMillis = PARTS_WAIT, easing = TroupeEasing.Out)
        else -> tween(PARTS_LEAVE, easing = TroupeEasing.Out)
    }
    val alpha = animateFloatAsState(if (open) 1f else 0f, spec, label = "open-parts")
    val visible = remember(opening, alpha) { derivedStateOf { opening.isOpen || alpha.value > 0f || opening.progress > 0f } }
    return remember(alpha, visible) { OpenParts(alpha, visible) }
}

private const val PARTS_WAIT = 60
private const val PARTS_LEAVE = 80

/** The draft. It opens the card when it gets the focus, and the card closes when its keyboard leaves. */
@Composable
private fun ComposerField(
    state: ComposerCardState,
    onEvent: (ComposerCardEvent) -> Unit,
    editor: ComposerEditor,
    focusRequester: FocusRequester,
    opening: ComposerOpening,
) {
    var focused by remember { mutableStateOf(false) }
    val window = LocalWindowInfo.current
    LaunchedEffect(opening, focused, window.isWindowFocused) {
        if (!focused || !window.isWindowFocused) return@LaunchedEffect
        opening.keyboardLeaves()
        // A sheet and the microphone take the focus first: they leave the card open.
        if (focused) opening.close()
    }
    val resting by remember(opening) { derivedStateOf { opening.progress == 0f } }
    editor.Content(
        ComposerEditorParams(
            draft = state.draft,
            onDraftChange = { onEvent(ComposerCardEvent.DraftChanged(it)) },
            placeholder = state.placeholder,
            enabled = state.enabled,
            focusRequester = focusRequester,
            contentDescription = state.inputLabel,
            onSubmitShortcut = { if (state.sendMode == SendMode.Send || state.sendMode == SendMode.Queue) onEvent(ComposerCardEvent.Submit) },
            resting = resting,
        ),
        Modifier
            .testTag("composer-input")
            .onFocusChanged {
                focused = it.hasFocus
                if (it.hasFocus) opening.open()
            },
    )
}

/** Beside `+` while the files themselves are not on the screen: "1 photo", "2 files". Send takes them along. */
@Composable
private fun FilesCount(files: List<PendingAttachment>) {
    val words = filesInWords(files)
    Text(
        words,
        style = TroupeTheme.typography.control,
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(end = 8.dp).testTag("composer-files-count").semantics { contentDescription = "$words attached" },
    )
}

internal fun filesInWords(files: List<PendingAttachment>): String {
    val one = if (files.all { it.mimeType.startsWith("image/") }) "photo" else "file"
    return "${files.size} $one${if (files.size == 1) "" else "s"}"
}

/**
 * Above, menu, banner and dock over the card, 8dp apart, less when there is no room for that; the dock
 * touches the card. The card is measured first and leaves the first thing above it room for its buttons.
 * The rest gets what is left, most important first, and what cannot show its own buttons any more is
 * left out until there is room.
 */
private object ComposerStack : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val (above, menu, banner, dock, card) = measurables
        val width = constraints.maxWidth
        var left = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        val first = above.firstOrNull()
        val leastFirst = first?.minIntrinsicHeight(width) ?: 0
        val leastCard = if (first == null) 0 else card.single().minIntrinsicHeight(width)
        val gap = (left - leastCard - leastFirst).coerceIn(0, 8.dp.roundToPx())
        fun Measurable.take(height: Int, space: Int = gap) =
            measure(Constraints(maxWidth = width, maxHeight = height.coerceAtLeast(0))).also { left -= it.height + space }

        fun Measurable.takeIfItFits() = measureIfItFits(width, left - gap)?.also { left -= it.height + gap }

        val held = if (first == null) 0 else leastFirst + gap
        val composer = card.single().take(maxOf(left - held, leastCard), space = 0)
        val cards = above.mapNotNull { if (it === first) it.take(left - gap) else it.takeIfItFits() }
        val banners = banner.mapNotNull { it.takeIfItFits() }
        val docked = dock.map { it.take(left, space = 0) }
        // The menu is a lazy list, which has no least height to ask for: it scrolls in whatever is left.
        val menus = if (left > gap) menu.map { it.take(left - gap) } else emptyList()

        val spaced = cards + menus + banners
        val rest = docked + composer
        return layout(width, spaced.sumOf { it.height + gap } + rest.sumOf { it.height }) {
            var y = 0
            spaced.forEach {
                it.placeRelative(0, y)
                y += it.height + gap
            }
            rest.forEach {
                it.placeRelative(0, y)
                y += it.height
            }
        }
    }
}

/** The sheets every [Composer] opens: "Add to chat", the model and mode sheets and an attachment's preview. Place over the whole screen. */
@Composable
internal fun ComposerSheets(
    addOpen: Boolean,
    enabled: Boolean,
    draft: ComposerDraft,
    assist: ComposerAssist,
    picker: ModelPickerState,
    onClose: () -> Unit,
    onAssist: (AssistEvent) -> Unit,
    onPicker: (ModelPickerEvent) -> Unit,
    context: ContextMeter? = null,
    onCompact: () -> Unit = {},
) {
    val pick = rememberAttachmentPickers(onAssist)
    AddToChatSheet(
        visible = addOpen,
        enabled = enabled,
        assist = assist,
        attached = draft.attachments.mapTo(HashSet()) { it.id },
        onDismiss = onClose,
        onPick = { source ->
            onClose()
            pick(source)
        },
        onAssist = onAssist,
    )
    ModelSheet(picker, context, onEvent = onPicker, onCompact = {
        onPicker(ModelPickerEvent.Close)
        onCompact()
    })
    ModeSheet(picker, onEvent = onPicker)
    val open = assist.local.openAttachment
    val preview = remember(draft.attachments, open) {
        val index = draft.attachments.indexOfFirst { it.id == open }
        if (index < 0) null else previewOf(draft.attachments.map { it.sent() }, index)
    }
    AttachmentPreviewHost(preview, onDismiss = { onAssist(AssistEvent.CloseAttachment) })
}

/** A tool of the card: a glyph in a 40dp square, with the fill of a press. */
@Composable
internal fun ToolButton(icon: ImageVector, label: String, tag: String, enabled: Boolean = true, iconSize: Dp = 22.dp, onClick: () -> Unit) {
    ToolbarIconButton(icon, label, onClick, Modifier.testTag(tag), iconSize, enabled)
}

/** Send: a blue circle once there is something to send, muted until then. The tap turns the arrow into a spinner until there is a turn to stop. */
@Composable
private fun SendButton(mode: SendMode, onClick: () -> Unit, label: String) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Primary,
        height = 36.dp,
        horizontalPadding = 0.dp,
        shape = CircleShape,
        enabled = mode.enabled,
        working = mode == SendMode.Sending,
        contentDescription = label,
        modifier = Modifier.padding(2.dp).size(36.dp).testTag("composer-send"),
    ) {
        if (mode == SendMode.Sending) {
            TroupeSpinner(size = 18.dp, tint = LocalContentColor.current)
        } else {
            Icon(TroupeIcons.ArrowUp, contentDescription = null, modifier = Modifier.size(20.dp))
        }
    }
}

/** Stop, always reachable while a turn runs: grey with a square, so nobody takes it for Send. */
@Composable
private fun StopButton(onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Secondary,
        height = 36.dp,
        horizontalPadding = 0.dp,
        shape = CircleShape,
        contentDescription = SendMode.Stop.label,
        modifier = Modifier.padding(2.dp).size(36.dp).testTag("composer-stop"),
    ) {
        Box(Modifier.size(11.dp).background(LocalContentColor.current, RoundedCornerShape(3.dp)))
    }
}

/** Puts the draft into the running turn. Send beside it waits for the next one. */
@Composable
private fun SteerButton(onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Secondary,
        height = 36.dp,
        horizontalPadding = 12.dp,
        shape = TroupeRadii.ButtonSmallShape,
        modifier = Modifier.testTag("composer-steer"),
    ) { Text("Steer", style = TroupeTheme.typography.control, maxLines = 1) }
}

@Composable
private fun MicButton(enabled: Boolean, onClick: () -> Unit) {
    val focus = LocalFocusManager.current
    ToolButton(ComposerGlyphs.Mic, "Dictate", "composer-mic", enabled, iconSize = 21.dp) {
        // The words replace the field, so the keyboard has nothing left to type into.
        focus.clearFocus()
        onClick()
    }
}

/** Puts the dictated words into the draft. Neutral: nothing is sent yet. */
@Composable
private fun UseWordsButton(enabled: Boolean, onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Secondary,
        height = 36.dp,
        horizontalPadding = 0.dp,
        shape = CircleShape,
        enabled = enabled,
        contentDescription = "Use dictated text",
        modifier = Modifier.padding(2.dp).size(36.dp).testTag("voice-use"),
    ) { Icon(TroupeIcons.Check, contentDescription = null, modifier = Modifier.size(20.dp)) }
}
