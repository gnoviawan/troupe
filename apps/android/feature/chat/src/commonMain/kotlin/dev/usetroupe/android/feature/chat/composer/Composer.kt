package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.sent
import dev.usetroupe.android.core.design.LocalOnRaised
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.raised
import dev.usetroupe.android.core.design.backClosesTyping
import dev.usetroupe.android.feature.chat.transcript.media.AttachmentPreviewHost
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.at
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
    /** For a line too short for [placeholder]. */
    val shortPlaceholder: String? = null,
    val enabled: Boolean = true,
    /** The draft can go into the running turn, so Steer stands beside Send. */
    val canSteer: Boolean = false,
    /** A chat's context window, drawn round the agent's logo. */
    val context: ContextMeter? = null,
    /** Whose [draft] it is, compared by identity: dictation is for the stay it began in. */
    val stay: Any? = null,
) {
    /** Nothing can be sent now, but there is a draft: the card opens to read it. */
    val isRead: Boolean get() = !enabled && !draft.isBlank
}

/** What a tap or a keystroke on [Composer] asks for; each screen maps it onto its own event. */
internal sealed interface ComposerCardEvent {
    data class DraftChanged(val draft: ComposerDraft) : ComposerCardEvent

    /** The card left while it listened: [words] were for the draft of [stay], and that can be another one than it holds now. */
    data class Spoken(val words: String, val stay: Any?) : ComposerCardEvent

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
 * files, the draft, and the model, mode and Send around it. Back ([ClosesOnBack]), a tap on the page and
 * the keyboard leaving close it, and the draft stays. Chat and Home both render this, so they cannot drift; what
 * differs comes in through [state] and the slots.
 *
 * On a short screen the card keeps its place and the rest gives way ([ComposerStack]). While
 * dictating it shows the words as they come and the waveform; a refused microphone puts a banner
 * above it.
 *
 * @param tray what the agent waits on, on one surface with the card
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
    tray: (@Composable () -> Unit)? = null,
    band: (@Composable ColumnScope.() -> Unit)? = null,
    context: (@Composable () -> Unit)? = null,
) {
    val onAssist: (AssistEvent) -> Unit = { onEvent(ComposerCardEvent.Assist(it)) }
    val onPicker: (ModelPickerEvent) -> Unit = { onEvent(ComposerCardEvent.Picker(it)) }
    val listening = voice.phase as? VoicePhase.Listening
    OpensByItself(opening, state, listening != null)
    val menu = state.menu.takeIf { opening.isOpen }
    Layout(
        contents = listOf(
            { if (menu != null) Box(with(opening) { Modifier.composerPart("menu") }) { InlineMenuPanel(menu, state.assist, onAssist, onPicker) } },
            { if (voice.phase == VoicePhase.Blocked) Box(with(opening) { Modifier.composerPart("banner") }) { MicBlockedBanner(onAllow = voice::allow) } },
            {
                CompositionLocalProvider(LocalOnRaised provides (tray != null)) {
                    ComposerCard(state, onEvent, voice, listening, editor, focusRequester, opening, band, context)
                }
            },
            { if (tray != null) Box(Modifier.raised(TroupeRadii.DockShape)) },
            { if (tray != null) Box(with(opening) { Modifier.composerPart("tray") }, propagateMinConstraints = true) { tray() } },
        ),
        modifier = modifier.fillMaxWidth(),
        measurePolicy = ComposerStack,
    )
}

/**
 * Back closes the open composer ([backClosesTyping]). It stands where the composer is, also while a card takes the composer's
 * place: the last one to come takes Back first, and this one may never come after a sheet over it.
 */
@Composable
internal fun ClosesOnBack(opening: ComposerOpening, shown: Boolean = true) =
    SystemBackHandler(enabled = backClosesTyping && shown && opening.isOpen) { opening.close() }

/** Dictation, a pick from the `+` sheet and a refused file go on in the open card, so they open it. A draft that comes back does not. */
@Composable
private fun OpensByItself(opening: ComposerOpening, state: ComposerCardState, listening: Boolean) {
    LaunchedEffect(listening) { if (listening) opening.open() }
    val picks = state.draft.attachments.size + state.assist.local.adding.size + state.draft.tokens.size
    val seen = remember { mutableIntStateOf(picks) }
    LaunchedEffect(picks) {
        if (picks > seen.intValue && !state.assist.local.untouched) opening.open()
        seen.intValue = picks
    }
    val local = state.assist.local
    LaunchedEffect(local.notice, local.refusals) { if (local.notice != null) opening.open() }
}

/** There are files over the draft, or a place for one that is still coming. */
private val ComposerCardState.hasFiles: Boolean get() = draft.attachments.isNotEmpty() || assist.local.adding.isNotEmpty()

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
    val use = { voice.use().takeIf { it.isNotBlank() }?.let { onEvent(ComposerCardEvent.DraftChanged(state.draft.insertDictation(it))) } }
    val leaves by rememberUpdatedState(onEvent)
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    // The words are only here, and the page can be made anew (a turned phone) or never come back. A page that is left
    // stops before it goes, and its model can have turned to another chat by then: so they go out with their stay.
    DisposableEffect(voice, state.stay, lifecycle) {
        val stay = state.stay
        val handOver = { voice.use().takeIf { it.isNotBlank() }?.let { leaves(ComposerCardEvent.Spoken(it, stay)) } }
        val stopped = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP && !(voice.phase as? VoicePhase.Listening)?.words.isNullOrEmpty()) handOver()
        }
        lifecycle.addObserver(stopped)
        onDispose {
            lifecycle.removeObserver(stopped)
            handOver()
        }
    }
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
    val hasMicrophone = listening == null && voice.phase != VoicePhase.Unavailable
    val steers = state.canSteer && opening.isOpen
    val first = rememberSharedPlace(if (listening != null) ComposerTool.CancelDictation else ComposerTool.Add)
    val beside = rememberSharedPlace(
        when {
            listening != null || state.sendMode != SendMode.Queue -> null
            steers -> ComposerTool.Steer
            else -> ComposerTool.Stop
        },
    )
    val last = rememberSharedPlace(
        when {
            listening != null -> ComposerTool.Use
            // In the line without Send the microphone is the last one.
            state.sendMode == SendMode.SendDisabled -> ComposerTool.Dictate.takeIf { hasMicrophone && !opening.isOpen }
            state.sendMode == SendMode.Stop -> ComposerTool.Stop
            state.sendMode == SendMode.Queue -> ComposerTool.Queue
            else -> ComposerTool.Send
        },
    )
    val focus = LocalFocusManager.current
    val parts = ComposerCardParts(
        band = { if (band != null) Column(content = band) },
        context = { if (context != null) shown.Part { context() } },
        files = {
            if (state.hasFiles) {
                shown.Part { AttachmentStrip(state.draft.attachments, state.assist.local.adding, state.enabled) { onEvent(ComposerCardEvent.Assist(it)) } }
            }
        },
        refusal = { state.assist.local.notice?.let { shown.Part { AttachmentRefusal(it, alone = !state.hasFiles) } } },
        refused = { state.assist.local.notice?.let { NotAdded(it, state.draft.attachments) } },
        text = {
            if (listening != null) DictatedWords(listening) else ComposerField(state, onEvent, editor, focusRequester, opening)
        },
        note = { listening?.problem?.let { VoiceProblemRow(it, voice, onLanguage = { choosingLanguage = true }) } },
        add = {
            if (listening != null) {
                ToolButton(TroupeIcons.X, "Cancel dictation", "voice-cancel", iconSize = 21.dp) {
                    first.tap {
                        voice.cancel()
                        opening.close()
                    }
                }
            } else {
                ToolButton(TroupeIcons.Plus, "Add to chat", "composer-add") { first.tap { onEvent(ComposerCardEvent.OpenAdd) } }
            }
        },
        count = { if (state.draft.attachments.isNotEmpty()) FilesCount(state.draft.attachments) },
        chips = {
            when {
                listening != null -> shown.Part { VoiceTools(listening, voice.languages, onLanguage = { choosingLanguage = true }) }
                // Steer needs the room, and the words are for the turn that runs on this model already.
                !(state.canSteer && state.sendMode == SendMode.Queue) -> {
                    val picker = if (state.enabled) state.picker else state.picker.copy(enabled = false)
                    shown.Part { ModelAndMode(picker, state.context) { beside.tap { onEvent(ComposerCardEvent.Picker(it)) } } }
                }
            }
        },
        more = {
            if (listening == null && state.sendMode == SendMode.Queue) {
                // While the reader writes, Steer has the place that Stop has in the line.
                if (steers) {
                    shown.Part { SteerButton { beside.tap { onEvent(ComposerCardEvent.Steer) } } }
                } else {
                    StopButton { beside.tap { onEvent(ComposerCardEvent.Stop) } }
                }
            }
        },
        microphone = {
            if (hasMicrophone) {
                MicButton(state.enabled) {
                    last.tap {
                        // The words replace the field, so the keyboard has nothing left to type into.
                        focus.clearFocus()
                        voice.start()
                    }
                }
            }
        },
        send = {
            val submit = { last.tap { onEvent(ComposerCardEvent.Submit) } }
            when {
                listening != null -> UseWordsButton(enabled = listening.problem == null || listening.words.isNotEmpty()) {
                    last.tap {
                        // Open before the field has the focus: a closed one would write its own draft over the words.
                        opening.open()
                        refocus = true
                        use()
                    }
                }
                state.sendMode == SendMode.Stop -> StopButton { last.tap { onEvent(ComposerCardEvent.Stop) } }
                state.sendMode == SendMode.SendDisabled -> shown.Part { SendButton(state.sendMode, submit, state.sendLabel) }
                // A button of its own, so a finger that is down on the one lets go of it when the other comes.
                else -> key(state.sendMode == SendMode.Queue) { SendButton(state.sendMode, submit, state.sendLabel) }
            }
        },
    )
    val typing = (state.enabled || state.isRead) && listening == null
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
    LaunchedEffect(opening, focused, window.isWindowFocused, state.enabled) {
        // A draft that is only read has no keyboard, so none that leaves closes it.
        if (!focused || !window.isWindowFocused || !state.enabled) return@LaunchedEffect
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
            shortPlaceholder = state.shortPlaceholder,
            enabled = state.enabled || state.isRead,
            readOnly = state.isRead,
            focusRequester = focusRequester,
            contentDescription = state.inputLabel,
            onSubmitShortcut = { if (state.sendMode == SendMode.Send || state.sendMode == SendMode.Queue) onEvent(ComposerCardEvent.Submit) },
            resting = resting,
            isClosed = { !opening.isOpen },
            onFocusChange = {
                focused = it
                if (it) opening.open()
            },
        ),
        Modifier.testTag("composer-input"),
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

/**
 * In the place of [FilesCount] when [why] the last pick was refused has no room either: first with the [files]
 * that do go along, then without them for a narrow line. A screen reader says all of it with both.
 */
@Composable
private fun NotAdded(why: String, files: List<PendingAttachment>) {
    val count = files.takeIf { it.isNotEmpty() }?.let(::filesInWords)
    val said = if (count == null) why else "$why $count attached"
    if (count != null) NotAdded("$count, 1 not added", said, "composer-refused-one")
    NotAdded("Not added", said, "composer-refused")
}

@Composable
private fun NotAdded(words: String, said: String, tag: String) {
    Text(
        words,
        style = TroupeTheme.typography.control,
        color = TroupeTheme.colors.destructive,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(end = 8.dp).testTag(tag).semantics { contentDescription = said },
    )
}

internal fun filesInWords(files: List<PendingAttachment>): String {
    val one = if (files.all { it.mimeType.startsWith("image/") }) "photo" else "file"
    return "${files.size} $one${if (files.size == 1) "" else "s"}"
}

/**
 * Menu and banner over the card, 8dp apart, less when there is no room for that. The tray is right on the
 * card, and one surface is behind the two. The card is measured first and leaves the tray room for its
 * buttons. A tray that gets less than that is left out: nobody may allow what is not there to read.
 * The rest gets what is left, most important first, and what cannot show its own buttons any more is
 * left out until there is room.
 */
private object ComposerStack : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val (menu, banner, card, surface, tray) = measurables
        val width = constraints.maxWidth
        var left = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        val asks = tray.firstOrNull()
        val leastAsks = asks?.minIntrinsicHeight(width) ?: 0
        val leastCard = if (asks == null) 0 else card.single().minIntrinsicHeight(width)
        val gap = (left - leastCard - leastAsks).coerceIn(0, 8.dp.roundToPx())
        fun Measurable.take(height: Int, space: Int = gap) =
            measure(Constraints(maxWidth = width, maxHeight = height.coerceAtLeast(0))).also { left -= it.height + space }

        // Measured also when it cannot show: the layout may never settle over a part that is asked for its height and then left alone.
        fun Measurable.leaveOut(height: Int = Constraints.Infinity): Placeable? = null.also { measure(Constraints(width, width, 0, height)) }
        fun Measurable.takeIfItFits() = measureIfItFits(width, left - gap)?.also { left -= it.height + gap }

        val composer = card.single().take(maxOf(left - leastAsks, leastCard), space = 0)
        val asked = if (leastAsks <= left) asks?.take(left, space = 0) else asks?.leaveOut(height = 0)
        val banners = banner.mapNotNull { it.takeIfItFits() }
        // The menu is a lazy list, which has no least height to ask for: it scrolls in whatever is left.
        val menus = if (left > gap) menu.map { it.take(left - gap) } else emptyList()

        val spaced = menus + banners
        val rest = listOfNotNull(asked, composer)
        val under = surface.map { it.measure(Constraints.fixed(width, (asked?.height ?: 0) + composer.height)) }
        val height = spaced.sumOf { it.height + gap } + rest.sumOf { it.height }
        return layout(width, height) {
            under.forEach { it.placeRelative(0, height - it.height) }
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
    val place = LocalMediaPlace.current
    val preview = remember(draft.attachments, open, place) {
        val index = draft.attachments.indexOfFirst { it.id == open }
        if (index < 0) null else previewOf(draft.attachments.map { it.sent() }.at(place), index)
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
private fun MicButton(enabled: Boolean, onClick: () -> Unit) =
    ToolButton(ComposerGlyphs.Mic, "Dictate", "composer-mic", enabled, iconSize = 21.dp, onClick = onClick)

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
