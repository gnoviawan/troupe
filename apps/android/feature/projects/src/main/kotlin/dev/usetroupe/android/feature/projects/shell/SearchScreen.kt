package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.BasicTextField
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.keycap

/**
 * Search in every chat of the computer, by title, agent, branch, model or project, with one filter
 * for their state. Archived chats show only under theirs. The computer has no search in messages.
 */
@Composable
fun SearchScreen(search: SearchUi, onEvent: (ShellEvent) -> Unit, onBack: () -> Unit, modifier: Modifier = Modifier) {
    Column(
        modifier
            .fillMaxSize()
            .background(TroupeTheme.colors.background)
            .statusBarsPadding()
            .imePadding(),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = TroupeLayout.PageHeader).padding(start = 6.dp, end = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            HeaderAction(TroupeIcons.ArrowLeft, "Back", onClick = onBack)
            SearchField(search.query, search.opening, onQuery = { onEvent(ShellEvent.SetSearch(it)) }, modifier = Modifier.weight(1f))
        }
        Filters(search.filter, onPick = { onEvent(ShellEvent.SetSearchFilter(it)) })
        if (search.rows.isEmpty()) {
            if (search.loaded) NoMatch(search.query.trim())
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(bottom = 16.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()),
            ) {
                items(search.rows, key = { it.id }) { row ->
                    ChatListRow(
                        row = row,
                        onClick = { onEvent(ShellEvent.SelectChat(row.id)) },
                        onLongClick = { onEvent(ShellEvent.OpenChatActions(row.id)) },
                        showAgent = true,
                    )
                }
            }
        }
    }
}

/** One can be on; a second tap turns it off. */
@Composable
private fun Filters(picked: SearchFilter?, onPick: (SearchFilter?) -> Unit) {
    val colors = TroupeTheme.colors
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(start = 18.dp, end = 12.dp, bottom = 4.dp)) {
        SearchFilter.entries.forEach { filter ->
            val on = filter == picked
            Box(
                Modifier
                    .toggleable(
                        value = on,
                        interactionSource = null,
                        indication = null,
                        role = Role.Checkbox,
                        onValueChange = { onPick(if (it) filter else null) },
                    )
                    .padding(vertical = (TroupeTouch.Floor - FILTER_HEIGHT) / 2)
                    .then(if (on) Modifier.keycap(TroupeRadii.ButtonSmallShape) else Modifier)
                    .heightIn(min = FILTER_HEIGHT)
                    .padding(horizontal = 10.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(filter.label, style = TroupeTheme.typography.control, color = if (on) colors.foreground else colors.mutedForeground, maxLines = 1)
            }
        }
    }
}

private val FILTER_HEIGHT = 36.dp

@Composable
private fun NoMatch(query: String) {
    val type = TroupeTheme.typography
    val colors = TroupeTheme.colors
    Column(
        Modifier.fillMaxWidth().padding(start = 40.dp, end = 40.dp, top = 120.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("No chat matches", style = type.cardTitle, color = colors.foreground, textAlign = TextAlign.Center)
        Text(
            text = if (query.isEmpty()) "Nothing here right now." else "Nothing for \u201C$query\u201D.",
            style = type.body,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
        )
    }
}

/**
 * Focused when the page opens, so the keyboard is there. The field owns its text while it shows:
 * [query] seeds it, and the answer to a letter never comes back into it. It is not saved by itself, or
 * it would come back over the list of another query.
 */
@Composable
private fun SearchField(query: String, opening: Int, onQuery: (String) -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    var field by remember(opening) { mutableStateOf(TextFieldValue(query, TextRange(query.length))) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    fun change(next: TextFieldValue) {
        val changed = next.text != field.text
        field = next
        if (changed) onQuery(next.text)
    }
    Row(
        modifier.heightIn(min = 44.dp).background(colors.muted, TroupeRadii.ButtonShape).padding(start = 14.dp),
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
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 10.dp)
                .focusRequester(focus)
                .semantics { contentDescription = "Search" },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (field.text.isEmpty()) {
                        Text(
                            text = "Title, agent, branch or model",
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
