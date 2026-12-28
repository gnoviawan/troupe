package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.SearchHeader
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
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
        SearchHeader(
            query = search.query,
            onQuery = { onEvent(ShellEvent.SetSearch(it)) },
            onBack = onBack,
            placeholder = "Title, agent, branch or model",
            label = "Search",
            opening = search.opening,
        )
        Filters(search.filter, onPick = { onEvent(ShellEvent.SetSearchFilter(it)) })
        if (search.rows.isEmpty()) {
            if (search.loaded) {
                val query = search.query.trim()
                PageNote(if (query.isEmpty()) "Nothing here right now." else "Nothing for \u201C$query\u201D.", title = "No chat matches")
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(bottom = 16.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()),
            ) {
                items(search.rows, key = { it.id }) { row ->
                    ChatRow(
                        row = row,
                        onClick = { onEvent(ShellEvent.SelectChat(row.id)) },
                        onLongClick = { onEvent(ShellEvent.OpenChatMenu(row.id)) },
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
                Text(filter.label, style = TroupeTheme.typography.sheetRowTitle, color = if (on) colors.foreground else colors.mutedForeground, maxLines = 1)
            }
        }
    }
}

private val FILTER_HEIGHT = 36.dp
