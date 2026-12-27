package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * `#b-search`: chat titles across every project and quick chat on the computer, grouped by where
 * each chat lives. The host has no message search, so only titles match. Back is the caller's.
 */
@Composable
fun SearchScreen(
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val results = state.searchResults
    val empty = results.emptyMessage
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding()
            .imePadding(),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp)
                .padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TroupeIconButton(icon = TroupeIcons.ArrowLeft, contentDescription = "Back", onClick = onBack, iconSize = 20.dp)
            SearchField(query = state.search, onQuery = { onEvent(ShellEvent.SetSearch(it)) }, modifier = Modifier.weight(1f))
            Spacer(Modifier.width(4.dp))
        }
        when {
            state.search.isBlank() -> Text(
                text = "Search every project and quick chat on ${state.host?.name ?: "this computer"}.",
                style = TroupeTheme.typography.body,
                color = colors.mutedForeground,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
            )
            empty != null -> CenteredNote(empty)
            else -> LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(bottom = 16.dp),
            ) {
                results.groups.forEach { group ->
                    item(key = "group " + group.label) { SectionLabel(group.label, count = group.rows.size) }
                    items(group.rows, key = { it.id }) { row ->
                        ChatRow(
                            row,
                            onClick = { onEvent(ShellEvent.SelectChat(row.id)) },
                            onLongClick = { onEvent(ShellEvent.OpenChatActions(row.id)) },
                        )
                    }
                }
            }
        }
    }
}

/** `.b-field`: a rounded well with the search glyph, focused on entry, and a clear button once typed in. */
@Composable
private fun SearchField(query: String, onQuery: (String) -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(22.dp)
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Row(
        modifier
            .heightIn(min = 44.dp)
            .background(colors.secondary, shape)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .padding(start = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
        BasicTextField(
            value = query,
            onValueChange = onQuery,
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
                    if (query.isEmpty()) {
                        Text(text = "Search chat titles", style = style, color = colors.mutedForeground, maxLines = 1)
                    }
                    inner()
                }
            },
        )
        if (query.isNotEmpty()) {
            TroupeIconButton(
                icon = TroupeIcons.X,
                contentDescription = "Clear search",
                onClick = { onQuery("") },
                iconSize = 16.dp,
                tint = colors.mutedForeground,
            )
        } else {
            Spacer(Modifier.width(14.dp))
        }
    }
}
