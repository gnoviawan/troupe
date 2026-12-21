package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme

/** What a composer editor is handed. */
@Stable
class ComposerEditorParams(
    val draft: ComposerDraft,
    val onDraftChange: (ComposerDraft) -> Unit,
    val placeholder: String,
    val enabled: Boolean,
    /** A send is in flight: the field dims to 60% and takes no input. */
    val dimmed: Boolean,
    val focusRequester: FocusRequester,
    val contentDescription: String,
    /** Ctrl/Cmd+Enter from a hardware keyboard. Plain Enter inserts a newline on a phone. */
    val onSubmitShortcut: () -> Unit,
)

/**
 * The text field inside the composer and the launcher. v1 is [PlainTextComposerEditor]; an editor
 * with inline skill/file pills implements this later without touching the composer.
 */
@Stable
interface ComposerEditor {
    @Composable
    fun Content(params: ComposerEditorParams, modifier: Modifier)
}

/**
 * Plain multiline text: 16/26 `foreground`, 24dp min and 120dp max height then it scrolls
 * (`ChatComposerEditor.tsx:344`, `chat-layout.ts:179-180`), a one-line muted placeholder, the
 * Enter key inserts a newline (`enterkeyhint=enter`).
 */
object PlainTextComposerEditor : ComposerEditor {
    @Composable
    override fun Content(params: ComposerEditorParams, modifier: Modifier) {
        val colors = TroupeTheme.colors
        val style = TroupeTheme.typography.field.copy(
            lineHeight = 26.sp,
            color = if (params.enabled) colors.foreground else colors.mutedForeground,
        )
        val draft = params.draft
        val external = TextFieldValue(draft.text, TextRange(draft.selectionStart, draft.selectionEnd))
        var local by remember { mutableStateOf(external) }
        // Keep the IME composition while the host echoes our own edits back.
        val shown = if (local.text == external.text && local.selection == external.selection) local else external
        BasicTextField(
            value = shown,
            onValueChange = {
                local = it
                params.onDraftChange(draft.withText(it.text, it.selection.start, it.selection.end))
            },
            enabled = params.enabled && !params.dimmed,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Default,
            ),
            minLines = 1,
            modifier = modifier
                .fillMaxWidth()
                .heightIn(min = 24.dp, max = 120.dp)
                .alpha(if (params.dimmed) 0.6f else 1f)
                .focusRequester(params.focusRequester)
                .onPreviewKeyEvent { event ->
                    val submit = event.type == KeyEventType.KeyDown && event.key == Key.Enter &&
                        (event.isCtrlPressed || event.isMetaPressed)
                    if (submit) params.onSubmitShortcut()
                    submit
                }
                .semantics { contentDescription = params.contentDescription },
            decorationBox = { inner ->
                Box {
                    if (draft.text.isEmpty()) {
                        Text(
                            params.placeholder,
                            style = style.copy(color = colors.mutedForeground),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    inner()
                }
            },
        )
    }
}
