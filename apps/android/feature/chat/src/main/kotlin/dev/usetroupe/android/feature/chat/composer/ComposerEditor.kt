package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd

/** What a composer editor is handed. */
@Stable
class ComposerEditorParams(
    val draft: ComposerDraft,
    val onDraftChange: (ComposerDraft) -> Unit,
    val placeholder: String,
    /** What stands there when [placeholder] does not fit its line. */
    val shortPlaceholder: String? = null,
    val enabled: Boolean,
    val focusRequester: FocusRequester,
    val contentDescription: String,
    /** Ctrl/Cmd+Enter from a hardware keyboard. Plain Enter inserts a newline on a phone. */
    val onSubmitShortcut: () -> Unit,
    /** The draft can be read and scrolled, and nothing changes it. */
    val readOnly: Boolean = false,
    /** The composer is its one line: the field shows how the draft starts. */
    val resting: Boolean = false,
    /** The composer is closed. A tap goes on with the draft then: the caret goes to its end. */
    val isClosed: () -> Boolean = { false },
    val onFocusChange: (Boolean) -> Unit = {},
)

/** The text field inside the composer and the launcher. */
@Stable
interface ComposerEditor {
    @Composable
    fun Content(params: ComposerEditorParams, modifier: Modifier)
}

/**
 * The draft field: it grows to six lines and then scrolls, a one-line muted placeholder, the Enter
 * key inserts a newline.
 *
 * The value stays plain text and a visual transform draws the picked commands, skills and files
 * ([tokenText]). The keyboard, the clipboard and TalkBack then work on readable text, and
 * [ComposerDraft.withText] is the one place that keeps a pill whole.
 */
object PlainTextComposerEditor : ComposerEditor {
    @Composable
    override fun Content(params: ComposerEditorParams, modifier: Modifier) {
        val colors = TroupeTheme.colors
        val style = TroupeTheme.typography.field.copy(
            color = if (params.enabled && !params.readOnly) colors.foreground else colors.mutedForeground,
        )
        val editing = remember { DraftEditing(params.draft) }
        LaunchedEffect(params.draft) { editing.sync(params.draft) }
        val tokens = editing.draft.tokens
        val text = editing.draft.text
        val styled = remember(text, tokens, colors) { tokenText(text, tokens, colors) }
        val transform = remember(styled) {
            if (tokens.isEmpty()) {
                VisualTransformation.None
            } else {
                VisualTransformation { if (it.text == text) tokenTransform(styled) else TransformedText(it, OffsetMapping.Identity) }
            }
        }
        var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
        val scroll = rememberScrollState()
        LaunchedEffect(params.resting) { if (params.resting) scroll.scrollTo(0) }
        var wakes by remember { mutableIntStateOf(0) }
        LaunchedEffect(wakes) { if (wakes > 0) scroll.scrollTo(scroll.maxValue) }
        val edit = { value: TextFieldValue -> editing.edit(value)?.let { params.onDraftChange(it.over(params.draft)) } }
        val more = params.resting && (layout?.lineCount ?: 0) > 1
        val line = with(LocalDensity.current) { lineOf(style).toDp() }
        // The field scrolls from outside, so the glyphs drawn behind it move with the text.
        Box(
            modifier
                .fillMaxWidth()
                .wakes(params.isClosed, params.focusRequester)
                .then(if (more) Modifier.fadeEnd() else Modifier)
                .heightIn(min = line, max = line * DRAFT_LINES)
                .verticalScroll(scroll),
        ) {
            BasicTextField(
                value = editing.value,
                onValueChange = { edit(it) },
                enabled = params.enabled,
                readOnly = params.readOnly,
                textStyle = style,
                cursorBrush = SolidColor(colors.foreground),
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.Sentences,
                    imeAction = ImeAction.Default,
                ),
                minLines = 1,
                visualTransformation = transform,
                onTextLayout = { layout = it },
                modifier = Modifier
                    .fillMaxWidth()
                    .tokenGlyphs(styled) { layout }
                    .focusRequester(params.focusRequester)
                    .onFocusChanged {
                        if (it.hasFocus && params.isClosed() && !params.readOnly) {
                            edit(TextFieldValue(editing.draft.text, TextRange(editing.draft.text.length)))
                            wakes++
                        }
                        params.onFocusChange(it.hasFocus)
                    }
                    .onPreviewKeyEvent { event ->
                        val submit = event.type == KeyEventType.KeyDown && event.key == Key.Enter &&
                            (event.isCtrlPressed || event.isMetaPressed)
                        if (submit) params.onSubmitShortcut()
                        submit
                    }
                    .semantics { contentDescription = params.contentDescription },
                decorationBox = { inner ->
                    Box {
                        if (text.isEmpty()) {
                            Placeholder(params.placeholder, params.shortPlaceholder, style.copy(color = colors.mutedForeground))
                        }
                        inner()
                    }
                },
            )
        }
    }
}

/** One line. [short] stands for [words] that do not fit, and a screen reader reads the words all the same. */
@Composable
private fun Placeholder(words: String, short: String?, style: TextStyle) {
    val line: @Composable (String, Modifier) -> Unit = { text, modifier ->
        Text(text, modifier, style = style, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    if (short == null) return line(words, Modifier)
    Layout(
        content = {
            line(words, Modifier)
            line(short, Modifier.clearAndSetSemantics { testTag = "short-placeholder" })
        },
    ) { (all, part), constraints ->
        val fits = all.maxIntrinsicWidth(Constraints.Infinity) <= constraints.maxWidth
        // Both are measured: a part that is asked for its size and then not measured can keep the composer in a loop.
        val lines = all.measure(constraints) to part.measure(constraints)
        val shown = if (fits) lines.first else lines.second
        layout(shown.width, shown.height) { shown.placeRelative(0, 0) }
    }
}

/** Takes a tap on the closed line from the field, which would put the caret under the finger. A long press still selects. */
private fun Modifier.wakes(isClosed: () -> Boolean, field: FocusRequester): Modifier = composed {
    val closed by rememberUpdatedState(isClosed)
    pointerInput(field) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            if (!closed()) return@awaitEachGesture
            val up = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) { waitForUpOrCancellation(PointerEventPass.Initial) }
            if (up != null) {
                up.consume()
                field.requestFocus()
            }
        }
    }
}

/** The draft grows to this many lines, then it scrolls. */
internal const val DRAFT_LINES = 6

/** The text, selection and pills of this draft over [current], whose attachments may be newer. */
private fun ComposerDraft.over(current: ComposerDraft): ComposerDraft =
    copy(attachments = current.attachments, skillPaths = current.skillPaths + skillPaths)

/**
 * What the draft field shows while the host's state catches up. The host echoes each edit back a
 * little later; an echo is skipped, so a fast typist's newer text and the keyboard's composition
 * stay. Any other draft (a pick, a send, an edit and resend) replaces the field.
 */
@Stable
internal class DraftEditing(initial: ComposerDraft) {
    var draft by mutableStateOf(initial)
        private set
    var value by mutableStateOf(initial.fieldValue())
        private set

    private val sent = ArrayDeque<ComposerDraft>()

    /** The pills each recent text had. The field's undo hands back only the text. */
    private val history = ArrayDeque<ComposerDraft>()

    /** The draft after the field reports [next], or null when nothing changed for the host. */
    fun edit(next: TextFieldValue): ComposerDraft? {
        val before = draft
        val undone = history.lastOrNull { it.text == next.text }?.tokens.orEmpty()
        val edited = before.withText(next.text, next.selection.start, next.selection.end, undone)
        // Keep the composition while the text is the keyboard's own; a corrected text ends it.
        value = if (edited.text == next.text) next.copy(selection = edited.range) else edited.fieldValue()
        if (edited.sameText(before)) return null
        show(edited)
        sent += edited
        return edited
    }

    fun sync(host: ComposerDraft) {
        val echo = sent.indexOfFirst { it.sameText(host) }
        if (echo >= 0) {
            repeat(echo + 1) { sent.removeFirst() }
            return
        }
        sent.clear()
        if (host.sameText(draft)) return
        show(host)
        value = host.fieldValue()
    }

    private fun show(next: ComposerDraft) {
        if (draft.tokens.isNotEmpty()) {
            history += draft
            if (history.size > HISTORY) history.removeFirst()
        }
        draft = next
    }

    private companion object {
        const val HISTORY = 50
    }
}

private val ComposerDraft.range: TextRange get() = TextRange(selectionStart, selectionEnd)

private fun ComposerDraft.fieldValue(): TextFieldValue = TextFieldValue(text, range)

private fun ComposerDraft.sameText(other: ComposerDraft): Boolean =
    text == other.text && range == other.range && tokens == other.tokens
