package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.composer.sent
import dev.usetroupe.android.core.design.LocalOnRaised
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.pressScale
import dev.usetroupe.android.core.design.raised
import dev.usetroupe.android.core.design.troupeShadow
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
    /** The input's spoken name: "Message", "Agent prompt" or "Start a task". */
    val inputLabel: String,
    val sendMode: SendMode,
    /** Send's spoken name; a screen with no chat yet says "Start chat". */
    val sendLabel: String = sendMode.label,
    val enabled: Boolean = true,
)

/** What a tap or a keystroke on [Composer] asks for; each screen maps it onto its own event. */
internal sealed interface ComposerCardEvent {
    data class DraftChanged(val draft: ComposerDraft) : ComposerCardEvent

    /** Send, or Queue while a turn runs. */
    data object Submit : ComposerCardEvent
    data object Stop : ComposerCardEvent
    data object OpenAdd : ComposerCardEvent
    data class Assist(val event: AssistEvent) : ComposerCardEvent
    data class Picker(val event: ModelPickerEvent) : ComposerCardEvent
}

/**
 * The one composer: the `@` or `/` menu, then the card with its attachments, input and toolbar
 * (`+`, the agent pill, mic, Send). Chat, New chat and Home all render this, so they cannot drift;
 * what differs comes in through [state] and three slots.
 *
 * On a short screen the card keeps its place and the rest gives way ([ComposerStack]). While
 * dictating, the card is the [DictationCard] (chat spec v2 H1); a refused microphone puts a
 * banner above it (H3).
 *
 * @param above over the menu: a chat's queue and notices, the most important first
 * @param tray what the agent waits on, on one surface with the card
 * @param dock attached to the card's top edge: a chat's work strip, New chat's context strip
 * @param band the card's first rows: a notice, the edit label, a launch banner
 */
@Composable
internal fun Composer(
    state: ComposerCardState,
    onEvent: (ComposerCardEvent) -> Unit,
    voice: VoiceInput,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    focusRequester: FocusRequester = remember { FocusRequester() },
    above: @Composable () -> Unit = {},
    tray: (@Composable () -> Unit)? = null,
    dock: @Composable () -> Unit = {},
    band: @Composable () -> Unit = {},
) {
    val onAssist: (AssistEvent) -> Unit = { onEvent(ComposerCardEvent.Assist(it)) }
    val onPicker: (ModelPickerEvent) -> Unit = { onEvent(ComposerCardEvent.Picker(it)) }
    val card: @Composable () -> Unit = {
        val listening = voice.phase as? VoicePhase.Listening
        if (listening != null) {
            DictationCard(voice, listening) { words -> onEvent(ComposerCardEvent.DraftChanged(state.draft.insertDictation(words))) }
        } else {
            ComposerCard(
                extras = {
                    band()
                    AttachmentStrip(state.draft.attachments, state.assist.local.notice, enabled = state.enabled, onAssist = onAssist)
                },
                input = {
                    ComposerInput(
                        draft = state.draft,
                        placeholder = state.placeholder,
                        enabled = state.enabled,
                        contentDescription = state.inputLabel,
                        editor = editor,
                        onDraftChange = { onEvent(ComposerCardEvent.DraftChanged(it)) },
                        onSubmitShortcut = { if (state.sendMode == SendMode.Send || state.sendMode == SendMode.Queue) onEvent(ComposerCardEvent.Submit) },
                        focusRequester = focusRequester,
                        // A long draft scrolls in what is left, down to one line.
                        modifier = Modifier.leastHeight(15.dp, TroupeTheme.typography.field.copy(lineHeight = 26.sp)),
                    )
                },
            ) {
                ComposerToolbar(onAdd = { onEvent(ComposerCardEvent.OpenAdd) }, picker = state.picker, onPicker = onPicker) {
                    if (voice.phase != VoicePhase.Unavailable) MicButton(enabled = state.enabled, onClick = voice::start)
                    when (state.sendMode) {
                        SendMode.Queue -> {
                            StopButton(prominent = false, onClick = { onEvent(ComposerCardEvent.Stop) })
                            QueueButton(onClick = { onEvent(ComposerCardEvent.Submit) })
                        }
                        SendMode.Stop -> StopButton(prominent = true, onClick = { onEvent(ComposerCardEvent.Stop) })
                        SendMode.Send, SendMode.SendDisabled, SendMode.Sending ->
                            SendButton(state.sendMode, onClick = { onEvent(ComposerCardEvent.Submit) }, label = state.sendLabel)
                    }
                }
            }
        }
    }
    val menu = state.menu
    Layout(
        contents = listOf(
            above,
            { if (menu != null) InlineMenuPanel(menu, state.assist, onAssist, onPicker) },
            { if (voice.phase == VoicePhase.Blocked) MicBlockedBanner(onAllow = voice::allow) },
            dock,
            { CompositionLocalProvider(LocalOnRaised provides (tray != null), content = card) },
            { if (tray != null) Box(Modifier.raised(TroupeRadii.DockShape)) },
            { if (tray != null) tray() },
        ),
        modifier = modifier.fillMaxWidth(),
        measurePolicy = ComposerStack,
    )
}

/**
 * Above, menu, banner and dock over the card, 8dp apart, less when there is no room for that; the dock
 * touches the card. The tray is right on the card, and one surface is behind the two. The card is measured
 * first and leaves the tray, or else the first thing above it, room for its buttons. A tray that gets less
 * than that is left out: nobody may allow what is not there to read.
 * The rest gets what is left, most important first, and what cannot show its own buttons any more is
 * left out until there is room.
 */
private object ComposerStack : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val (above, menu, banner, dock, card) = measurables
        val width = constraints.maxWidth
        var left = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        val (surface, tray) = measurables.drop(5)
        val asks = tray.firstOrNull()
        val first = asks ?: above.firstOrNull()
        val leastFirst = first?.minIntrinsicHeight(width) ?: 0
        val leastCard = if (first == null) 0 else card.single().minIntrinsicHeight(width)
        val gap = (left - leastCard - leastFirst).coerceIn(0, 8.dp.roundToPx())
        fun Measurable.take(height: Int, space: Int = gap) =
            measure(Constraints(maxWidth = width, maxHeight = height.coerceAtLeast(0))).also { left -= it.height + space }

        // Measured also when it cannot show: the layout may never settle over a part that is asked for its height and then left alone.
        fun Measurable.leaveOut(height: Int = Constraints.Infinity): Placeable? = null.also { measure(Constraints(width, width, 0, height)) }
        fun Measurable.takeIfItFits() = if (minIntrinsicHeight(width) <= left - gap) take(left - gap) else leaveOut()

        val held = leastFirst + if (first == null || first === asks) 0 else gap
        val composer = card.single().take(maxOf(left - held, leastCard), space = 0)
        val asked = if (leastFirst <= left) asks?.take(left, space = 0) else asks?.leaveOut(height = 0)
        val cards = above.mapNotNull { if (it === first) it.take(left - gap) else it.takeIfItFits() }
        val banners = banner.mapNotNull { it.takeIfItFits() }
        val docked = dock.map { it.take(left, space = 0) }
        // The menu is a lazy list, which has no least height to ask for: it scrolls in whatever is left.
        val menus = if (left > gap) menu.map { it.take(left - gap) } else emptyList()

        val spaced = cards + menus + banners
        val rest = docked + listOfNotNull(asked, composer)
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

/** The sheets every [Composer] opens: "Add to chat", the agent sheet and an attachment's preview. Place over the whole screen. */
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
    ModelSheet(picker, onEvent = onPicker)
    val open = assist.local.openAttachment
    val preview = remember(draft.attachments, open) {
        val index = draft.attachments.indexOfFirst { it.id == open }
        if (index < 0) null else previewOf(draft.attachments.map { it.sent() }, index)
    }
    AttachmentPreviewHost(preview, onDismiss = { onAssist(AssistEvent.CloseAttachment) })
}

/**
 * The composer card (mockup `.cmp`) on the raised surface. [extras] are a notice, the
 * edit row and the picked files; one that does not fit whole over [input] and [toolbar] is left out
 * until it does.
 */
@Composable
internal fun ComposerCard(extras: @Composable () -> Unit = {}, input: @Composable () -> Unit, toolbar: @Composable () -> Unit) {
    Layout(
        contents = listOf(extras, input, toolbar),
        modifier = Modifier
            .fillMaxWidth()
            .raised(TroupeRadii.DockShape),
        measurePolicy = ComposerCardParts,
    )
}

private object ComposerCardParts : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val (extras, inputs, toolbars) = measurables
        val width = constraints.maxWidth
        fun Measurable.upTo(height: Int) = measure(Constraints(maxWidth = width, maxHeight = height.coerceAtLeast(0)))
        val room = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        val toolbar = toolbars.single().upTo(room)
        var left = room - toolbar.height
        val leastInput = inputs.single().minIntrinsicHeight(width)
        val shown = extras.mapNotNull { extra ->
            extra.upTo(MAX_ROOM).takeIf { it.height + leastInput <= left }?.also { left -= it.height }
        }
        val parts = shown + inputs.single().upTo(left) + toolbar
        return layout(width, parts.sumOf { it.height }) {
            var y = 0
            parts.forEach {
                it.placeRelative(0, y)
                y += it.height
            }
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<List<IntrinsicMeasurable>>, width: Int): Int =
        measurables.drop(1).sumOf { it.single().minIntrinsicHeight(width) }
}

/**
 * The input row: padding 11 / 14 / 2 / 16, gap 4 (`chat-layout.ts:178`). A tap anywhere in the
 * row's padding focuses the field (`ChatInputBar.tsx:806`).
 */
@Composable
private fun ComposerInput(
    draft: ComposerDraft,
    placeholder: String,
    enabled: Boolean,
    contentDescription: String,
    editor: ComposerEditor,
    onDraftChange: (ComposerDraft) -> Unit,
    onSubmitShortcut: () -> Unit,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester = remember { FocusRequester() },
) {
    Row(
        modifier
            .fillMaxWidth()
            .clickable(interactionSource = null, indication = null, enabled = enabled) { focusRequester.requestFocus() }
            .padding(start = 16.dp, end = 14.dp, top = 13.dp, bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        editor.Content(
            ComposerEditorParams(
                draft = draft,
                onDraftChange = onDraftChange,
                placeholder = placeholder,
                enabled = enabled,
                focusRequester = focusRequester,
                contentDescription = contentDescription,
                onSubmitShortcut = onSubmitShortcut,
            ),
            Modifier.weight(1f).testTag("composer-input"),
        )
    }
}

/**
 * The phone toolbar: `+` (36), the model pill (shrinks and truncates), a spacer, then [trailing]
 * (`ChatInputBar.tsx:872-905`): padding bottom 6, start 4, end 6, gap 4.
 */
@Composable
private fun ComposerToolbar(
    onAdd: () -> Unit,
    picker: ModelPickerState,
    onPicker: (ModelPickerEvent) -> Unit,
    trailing: @Composable () -> Unit,
) {
    Row(
        Modifier.leastHeight(60.dp).fillMaxWidth().padding(start = 4.dp, end = 6.dp, top = 4.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ToolbarIconButton(
            icon = TroupeIcons.Plus,
            contentDescription = "Add to chat",
            modifier = Modifier.testTag("composer-add"),
            onClick = onAdd,
        )
        // The pill takes what it needs and truncates only when the row runs out; the space after
        // it is the toolbar's spacer, so the trailing button stays pinned to the end.
        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            ModelPill(picker, onClick = { onPicker(ModelPickerEvent.Open) }, modifier = Modifier.testTag("agent-picker"))
        }
        trailing()
    }
}

/**
 * Send (mockup `.sendb`): a 36dp circle, blue with the emboss once there is something to send,
 * muted until then. The tap keeps it blue and turns the arrow into a spinner until there is a turn
 * to stop.
 */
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
        modifier = Modifier.size(36.dp).testTag("composer-send"),
    ) {
        if (mode == SendMode.Sending) {
            TroupeSpinner(size = 18.dp, tint = LocalContentColor.current)
        } else {
            Icon(TroupeIcons.ArrowUp, contentDescription = null, modifier = Modifier.size(18.dp))
        }
    }
}

/**
 * Stop, always reachable while a turn runs. [prominent] (no draft, chat spec v2 `.sendb.stop`) is
 * Send's blue circle with the emboss and a white 12dp square; beside Queue (`.c-stopn`) it is the
 * raised neutral control.
 */
@Composable
private fun StopButton(prominent: Boolean, onClick: () -> Unit) {
    if (prominent) {
        ComposerButton(
            onClick = onClick,
            style = ComposerButtonStyle.Primary,
            height = 36.dp,
            horizontalPadding = 0.dp,
            shape = CircleShape,
            contentDescription = SendMode.Stop.label,
            modifier = Modifier.size(36.dp).testTag("composer-stop"),
        ) {
            Box(Modifier.size(12.dp).background(Color.White, RoundedCornerShape(3.dp)))
        }
        return
    }
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Box(
        Modifier
            .size(36.dp)
            .pressScale(interaction, true)
            .troupeShadow(TroupeTheme.shadows.control, CircleShape, fill = colors.controlFill)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = SendMode.Stop.label }
            .testTag("composer-stop"),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(12.dp).background(colors.foreground, RoundedCornerShape(2.dp)))
    }
}

/** The toolbar's mic (chat spec v2 `.tl` mic): starts dictation, asking for the microphone first. */
@Composable
private fun MicButton(enabled: Boolean, onClick: () -> Unit) {
    val focus = LocalFocusManager.current
    ToolbarIconButton(
        icon = ComposerGlyphs.Mic,
        contentDescription = "Dictate",
        // The waveform replaces the field, so the keyboard has nothing left to type into.
        onClick = {
            focus.clearFocus()
            onClick()
        },
        enabled = enabled,
        modifier = Modifier.testTag("composer-mic"),
    )
}

/** Queue (`.c-qbtn`): the one blue action while a turn runs, labelled, with the list-plus glyph. */
@Composable
private fun QueueButton(onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Primary,
        height = 36.dp,
        horizontalPadding = 13.dp,
        shape = CircleShape,
        contentDescription = SendMode.Queue.label,
        modifier = Modifier.testTag("composer-queue"),
    ) {
        Icon(TroupeIcons.ListPlus, contentDescription = null, modifier = Modifier.size(17.dp))
        Text("Queue", style = TroupeTheme.typography.row, fontWeight = FontWeight.Medium, maxLines = 1)
    }
}
