package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp

/**
 * The header of a search page: back, and the field in the title's place. It has the focus when the page
 * opens, so the keyboard is there. The field owns its text while it shows: [query] seeds it, and the answer
 * to a letter never comes back into it. It is not saved by itself, or it would come back over the list of
 * another query.
 *
 * @param label what it searches, for a screen reader
 * @param opening another value seeds the field again
 */
@Composable
fun SearchHeader(
    query: String,
    onQuery: (String) -> Unit,
    onBack: () -> Unit,
    placeholder: String,
    label: String,
    modifier: Modifier = Modifier,
    opening: Any? = Unit,
    busy: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    var field by remember(opening) { mutableStateOf(TextFieldValue(query, TextRange(query.length))) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    fun change(next: TextFieldValue) {
        val changed = next.text != field.text
        field = next
        if (changed) onQuery(next.text)
    }
    Row(
        modifier.testTag(PAGE_HEADER).fillMaxWidth().heightIn(min = TroupeLayout.PageHeader).padding(start = 6.dp, end = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        HeaderAction(TroupeIcons.ArrowLeft, "Back", onBack, Modifier.mirrorInRtl())
        Row(
            Modifier.weight(1f).heightIn(min = 44.dp).background(colors.muted, TroupeRadii.ButtonShape).padding(start = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BasicTextField(
                value = field,
                onValueChange = ::change,
                singleLine = true,
                textStyle = style,
                cursorBrush = SolidColor(colors.foreground),
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    imeAction = ImeAction.Search,
                ),
                keyboardActions = KeyboardActions(onSearch = { focusManager.clearFocus() }),
                modifier = Modifier
                    .weight(1f)
                    .padding(vertical = 10.dp)
                    .focusRequester(focus)
                    .semantics { contentDescription = label },
                decorationBox = { inner ->
                    Box(contentAlignment = Alignment.CenterStart) {
                        if (field.text.isEmpty()) {
                            Text(
                                text = placeholder,
                                style = style,
                                color = colors.mutedForeground,
                                maxLines = 1,
                                softWrap = false,
                                modifier = Modifier.fillMaxWidth().fadeEnd(),
                            )
                        }
                        inner()
                    }
                },
            )
            if (busy) TroupeSpinner(Modifier.padding(end = if (field.text.isEmpty()) 14.dp else 0.dp).semantics { contentDescription = "Searching" }, size = 14.dp)
            if (field.text.isNotEmpty()) {
                TroupeIconButton(
                    icon = TroupeIcons.X,
                    contentDescription = "Clear search",
                    onClick = { change(TextFieldValue()) },
                    iconSize = 18.dp,
                    tint = colors.mutedForeground,
                )
            }
        }
    }
}
