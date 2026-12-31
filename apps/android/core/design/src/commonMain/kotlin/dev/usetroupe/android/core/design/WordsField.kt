package dev.usetroupe.android.core.design

import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation

/**
 * `BasicTextField` over a plain string, for a field that can have words in it before somebody types. The cursor
 * stands behind the last letter from the start, so also the first letter that comes with the focus goes there. The
 * toolkit's own starts in front. A long line shows its start while the field has no focus.
 */
@Composable
fun WordsField(
    value: String,
    onValueChange: (String) -> Unit,
    textStyle: TextStyle,
    cursorBrush: Brush,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    singleLine: Boolean = false,
    minLines: Int = 1,
    maxLines: Int = if (singleLine) 1 else Int.MAX_VALUE,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    decorationBox: @Composable (inner: @Composable () -> Unit) -> Unit,
) {
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    var focused by remember { mutableStateOf(false) }
    val shown = when {
        value == field.text -> field
        // Words from outside, like a suggestion: a cursor that stood at the end is at the end of them.
        field.selection == TextRange(field.text.length) -> field.copy(text = value, selection = TextRange(value.length))
        else -> field.copy(text = value)
    }
    // Not for the words alone: a page can answer a frame late, and [field] is ahead of it then.
    SideEffect { if (shown.selection != field.selection || shown.composition != field.composition) field = shown }
    // A move of the cursor is no change, and one change is told once.
    var told by remember(value) { mutableStateOf(value) }
    BasicTextField(
        value = shown,
        onValueChange = { next ->
            field = next
            val changed = next.text != told
            told = next.text
            if (changed) onValueChange(next.text)
        },
        modifier = modifier.onFocusChanged { focused = it.isFocused },
        enabled = enabled,
        textStyle = textStyle,
        keyboardOptions = keyboardOptions,
        keyboardActions = keyboardActions,
        singleLine = singleLine,
        minLines = minLines,
        maxLines = maxLines,
        // A password field says that it is one by its transformation, so that one stays as it is.
        visualTransformation = if (focused || visualTransformation is PasswordVisualTransformation) {
            visualTransformation
        } else {
            remember(visualTransformation) { FromTheStart(visualTransformation) }
        },
        cursorBrush = cursorBrush,
        decorationBox = decorationBox,
    )
}

/** The field scrolls to where its cursor is drawn. This draws it in front and leaves the cursor itself where it is. */
private class FromTheStart(private val inner: VisualTransformation) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val drawn = inner.filter(text)
        return TransformedText(
            drawn.text,
            object : OffsetMapping {
                override fun originalToTransformed(offset: Int) = 0

                override fun transformedToOriginal(offset: Int) = drawn.offsetMapping.transformedToOriginal(offset)
            },
        )
    }
}
