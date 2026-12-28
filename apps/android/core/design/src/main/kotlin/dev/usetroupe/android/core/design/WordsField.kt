package dev.usetroupe.android.core.design

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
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
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation

/**
 * `BasicTextField` over a plain string, for a field that can have words in it before somebody types. When it gets
 * the focus without a tap, by itself or by Next on the keyboard, the cursor goes behind the last letter. The
 * toolkit's own leaves it in front, and typing goes before the words. Until then a long line shows its start.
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
    var field by remember { mutableStateOf(TextFieldValue(value)) }
    var focused by remember { mutableStateOf(false) }
    var touched by remember { mutableStateOf(false) }
    val shown = when {
        value == field.text -> field
        // Words from outside, like a suggestion: a cursor that stood at the end is at the end of them.
        focused && field.selection == TextRange(field.text.length) -> field.copy(text = value, selection = TextRange(value.length))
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
        modifier = modifier
            .onFocusChanged {
                // A tap sets the cursor itself, where the finger is.
                if (it.isFocused && !focused) field = if (touched) shown else atEnd(value)
                focused = it.isFocused
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    touched = true
                    try {
                        do {
                            val event = awaitPointerEvent(PointerEventPass.Final)
                        } while (event.changes.any { it.pressed })
                    } finally {
                        touched = false
                    }
                }
            },
        enabled = enabled,
        textStyle = textStyle,
        keyboardOptions = keyboardOptions,
        keyboardActions = keyboardActions,
        singleLine = singleLine,
        minLines = minLines,
        maxLines = maxLines,
        visualTransformation = visualTransformation,
        cursorBrush = cursorBrush,
        decorationBox = decorationBox,
    )
}

private fun atEnd(text: String) = TextFieldValue(text, TextRange(text.length))
