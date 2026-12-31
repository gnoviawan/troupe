package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.feature.chat.transcript.highlight.SyntaxHighlighter
import dev.usetroupe.android.feature.chat.transcript.highlight.SyntaxPalette
import dev.usetroupe.android.feature.chat.transcript.highlight.highlightedCode

/** The editor colours a draft up to this size on every keystroke; past it the draft is plain. */
private const val EDITOR_HIGHLIGHT_CHARS = 64_000

/** Drafts this view sent that the state has not echoed back yet. */
private const val MAX_PENDING_ECHOES = 16

/**
 * The extra-keys row above the keyboard (mockup `f-editor`): what code needs that a phone keyboard
 * buries. [insert] replaces the selection and the caret lands [caret] chars in, so a pair puts it
 * between; a key without [insert] moves the caret one char.
 */
private enum class ExtraKey(
    val label: String,
    val spoken: String,
    val insert: String?,
    val caret: Int = insert?.length ?: 0,
    val weight: Float = 1f,
) {
    Tab("Tab", "Tab", "  ", weight = 1.3f),
    Braces("{ }", "Braces", "{}", caret = 1),
    Parens("( )", "Parentheses", "()", caret = 1),
    Semicolon(";", "Semicolon", ";"),
    Equals("=", "Equals", "="),
    Quote("'", "Quote", "'"),
    Left("", "Move cursor left", null),
    Right("", "Move cursor right", null),
}

private fun TextFieldValue.press(key: ExtraKey): TextFieldValue {
    val start = selection.min
    val end = selection.max
    val insert = key.insert
    if (insert != null) {
        return TextFieldValue(text.substring(0, start) + insert + text.substring(end), TextRange(start + key.caret))
    }
    val caret = when {
        key == ExtraKey.Left && selection.collapsed -> (start - 1).coerceAtLeast(0)
        key == ExtraKey.Left -> start
        selection.collapsed -> (end + 1).coerceAtMost(text.length)
        else -> end
    }
    return TextFieldValue(text, TextRange(caret))
}

/** Colours the draft with the chat highlighter; the text and its offsets stay as typed. */
private class SyntaxTransformation(private val language: String?, private val palette: SyntaxPalette) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText =
        TransformedText(highlightedCode(text.text, language, palette, highlight = true), OffsetMapping.Identity)
}

/** One number per source line and `↳` on each wrapped row, from the field's own layout. */
private fun editorGutter(layout: TextLayoutResult?): String {
    if (layout == null) return "1"
    val text = layout.layoutInput.text.text
    val sb = StringBuilder()
    var number = 0
    for (i in 0 until layout.lineCount) {
        if (i > 0) sb.append('\n')
        val start = layout.getLineStart(i)
        if (i == 0 || (start in 1..text.length && text[start - 1] == '\n')) {
            number++
            sb.append(number)
        } else {
            sb.append('↳')
        }
    }
    return sb.toString()
}

/**
 * The editor (mockup `f-editor`, `f-conflict`). The draft is the state's: every edit goes out as
 * [FileViewEvent.Draft], and a draft the state changes on its own (undo, redo, Use theirs) replaces
 * the local text. A conflict makes the field read-only and pins [ConflictCard] where the extra keys
 * were.
 */
@Composable
internal fun ColumnScope.FileEditorPane(state: FileViewUiState, editor: EditorUi, onEvent: (FileViewEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val conflict = editor.conflict
    val line = when {
        conflict != null -> "Read-only until you choose"
        editor.save == SaveState.Dirty -> "Not saved"
        editor.save == SaveState.Saving -> "Saving…"
        editor.save == SaveState.Saved -> "Saved"
        else -> state.folder.ifEmpty { null }
    }
    PageHeader(
        title = state.name,
        onBack = { onEvent(FileViewEvent.CloseEditor) },
        line = line,
        lineDot = if (editor.save == SaveState.Dirty) colors.secondaryForeground else Color.Unspecified,
    ) {
        if (conflict == null) {
            HeaderAction(TroupeIcons.Undo2, "Undo", { onEvent(FileViewEvent.Undo) }, enabled = editor.canUndo)
            HeaderAction(TroupeIcons.Redo2, "Redo", { onEvent(FileViewEvent.Redo) }, enabled = editor.canRedo)
        }
        SaveButton(
            saving = editor.save == SaveState.Saving,
            enabled = editor.save == SaveState.Dirty && conflict == null,
            onClick = { onEvent(FileViewEvent.Save) },
        )
    }
    if (editor.error != null) {
        Text(
            editor.error,
            style = TroupeTheme.typography.listSecond,
            color = colors.destructive,
            modifier = Modifier
                .fillMaxWidth()
                .semantics { liveRegion = LiveRegionMode.Polite }
                .padding(horizontal = TroupeLayout.TextEdge, vertical = 4.dp),
        )
    }

    var selStart by rememberSaveable { mutableIntStateOf(0) }
    var selEnd by rememberSaveable { mutableIntStateOf(0) }
    var local by remember {
        val len = editor.draft.length
        mutableStateOf(TextFieldValue(editor.draft, TextRange(selStart.coerceIn(0, len), selEnd.coerceIn(0, len))))
    }
    val pending = remember { ArrayDeque<String>() }
    LaunchedEffect(editor.draft) {
        val external = editor.draft
        val echo = pending.indexOf(external)
        if (echo >= 0) {
            repeat(echo + 1) { pending.removeFirst() }
        } else if (external != local.text) {
            pending.clear()
            local = TextFieldValue(external, TextRange(local.selection.start.coerceAtMost(external.length)))
        }
    }
    val update: (TextFieldValue) -> Unit = { next ->
        val changed = next.text != local.text
        local = next
        selStart = next.selection.start
        selEnd = next.selection.end
        if (changed) {
            pending.addLast(next.text)
            if (pending.size > MAX_PENDING_ECHOES) pending.removeFirst()
            onEvent(FileViewEvent.Draft(next.text))
        }
    }

    val language = (state.body as? FileBody.Text)?.language
    BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
        val cardMax = maxHeight * 0.75f
        Column(Modifier.fillMaxSize()) {
            EditorField(
                value = local,
                onValueChange = update,
                name = state.name,
                language = language,
                readOnly = conflict != null,
                modifier = Modifier.weight(1f),
            )
            if (conflict == null) {
                ExtraKeys(onPress = { update(local.press(it)) })
            } else {
                ConflictCard(state.name, conflict, onEvent, Modifier.heightIn(max = cardMax))
            }
        }
    }
}

@Composable
private fun SaveButton(saving: Boolean, enabled: Boolean, onClick: () -> Unit) {
    TroupeButton(
        onClick = onClick,
        size = TroupeButtonSize.Phone,
        enabled = enabled,
        modifier = Modifier.semantics { if (saving) stateDescription = "Saving" },
    ) {
        if (saving) TroupeSpinner(size = 16.dp, tint = LocalContentColor.current)
        Text("Save", style = TroupeTheme.typography.button, color = LocalContentColor.current, maxLines = 1)
    }
}

@Composable
private fun EditorField(
    value: TextFieldValue,
    onValueChange: (TextFieldValue) -> Unit,
    name: String,
    language: String?,
    readOnly: Boolean,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val palette = if (colors.isDark) SyntaxPalette.Dark else SyntaxPalette.Light
    val style = fileCodeStyle().copy(color = palette.plain)
    val gutterStyle = fileGutterStyle().copy(color = colors.mutedForeground.copy(alpha = 0.75f))
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    val lineCount = remember(value.text) { value.text.count { it == '\n' } + 1 }
    val gutterWidth = fileGutterWidth(lineCount, LocalDensity.current)
    val gutter = remember(layout) { editorGutter(layout) }
    val highlight = !SyntaxHighlighter.isPlain(language) && value.text.length <= EDITOR_HIGHLIGHT_CHARS
    val transformation = remember(language, palette, highlight) {
        if (highlight) SyntaxTransformation(language, palette) else VisualTransformation.None
    }
    val focus = remember { FocusRequester() }
    LaunchedEffect(readOnly) { if (!readOnly) focus.requestFocus() }
    val shade = colors.foreground.copy(alpha = 0.05f)

    Box(
        modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .alpha(if (readOnly) 0.55f else 1f)
            .testTag("file-editor"),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .padding(top = 6.dp, bottom = 8.dp)
                .drawBehind {
                    val l = layout ?: return@drawBehind
                    if (readOnly) return@drawBehind
                    val offset = value.selection.start.coerceIn(0, l.layoutInput.text.length)
                    val line = l.getLineForOffset(offset)
                    val top = l.getLineTop(line)
                    drawRect(shade, topLeft = Offset(0f, top), size = Size(size.width, l.getLineBottom(line) - top))
                },
        ) {
            Text(
                gutter,
                style = gutterStyle,
                textAlign = TextAlign.End,
                modifier = Modifier
                    .width(gutterWidth)
                    .padding(end = 12.dp)
                    .clearAndSetSemantics {},
            )
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                readOnly = readOnly,
                textStyle = style,
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                ),
                visualTransformation = transformation,
                onTextLayout = { layout = it },
                cursorBrush = SolidColor(colors.foreground),
                modifier = Modifier
                    .weight(1f)
                    .padding(end = 10.dp)
                    .focusRequester(focus)
                    .semantics { contentDescription = if (readOnly) "$name, read-only" else "Edit $name" },
            )
        }
    }
}

@Composable
private fun ExtraKeys(onPress: (ExtraKey) -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(10.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border, TroupeHairline.Thin)
            .background(colors.background)
            .padding(6.dp),
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        for (key in ExtraKey.entries) {
            Box(
                Modifier
                    .weight(key.weight)
                    .height(48.dp)
                    .keycap(shape)
                    .border(BorderStroke(0.5.dp, colors.border), shape)
                    .semantics { contentDescription = key.spoken }
                    .clickable(role = Role.Button) { onPress(key) },
                contentAlignment = Alignment.Center,
            ) {
                when (key) {
                    ExtraKey.Left -> Icon(TroupeIcons.ArrowLeft, null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
                    ExtraKey.Right -> Icon(TroupeIcons.ArrowRight, null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
                    ExtraKey.Tab -> Text(
                        key.label,
                        style = TroupeTheme.typography.button.copy(fontSize = 13.sp, fontWeight = FontWeight.Medium),
                        color = colors.secondaryForeground,
                        maxLines = 1,
                        modifier = Modifier.clearAndSetSemantics {},
                    )
                    else -> Text(
                        key.label,
                        style = TroupeTheme.typography.code,
                        color = colors.foreground,
                        maxLines = 1,
                        modifier = Modifier.clearAndSetSemantics {},
                    )
                }
            }
        }
    }
}
