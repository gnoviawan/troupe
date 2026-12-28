package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SearchField
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * Git history of the project's checkout (mockup `f-history`): newest first, a dot per commit
 * with the one that is checked out in full ink, and every row opens the commit. System back is the
 * navigation stack's; the arrow is the only [HistoryEvent.Back].
 */
@Composable
fun HistoryScreen(state: HistoryUiState, onEvent: (HistoryEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding()
            .navigationBarsPadding()
            .imePadding()
            .testTag("git-history"),
    ) {
        PageHeader(title = state.title, onBack = { onEvent(HistoryEvent.Back) }, line = state.subtitle) {
            HeaderAction(
                if (state.searching) TroupeIcons.X else TroupeIcons.Search,
                if (state.searching) "Close search" else "Search history",
                { onEvent(HistoryEvent.ToggleSearch(!state.searching)) },
            )
        }
        if (state.searching) {
            val focus = remember { FocusRequester() }
            LaunchedEffect(Unit) { focus.requestFocus() }
            SearchField(
                value = state.query,
                onValueChange = { onEvent(HistoryEvent.Query(it)) },
                placeholder = "Message, author or hash",
                label = "Filter history",
                modifier = Modifier.focusRequester(focus),
            )
        }
        Segment(
            options = listOf(SegmentOption(HistoryScope.ThisBranch, "This branch"), SegmentOption(HistoryScope.AllBranches, "All branches")),
            selected = state.scope,
            onSelect = { onEvent(HistoryEvent.Scope(it)) },
            label = "Which commits",
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = if (state.searching) 8.dp else 2.dp, bottom = 6.dp),
        )
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                state.error != null -> PageNote(state.error, live = true)
                state.loading && state.rows.isEmpty() -> PageLoading("Loading history")
                state.rows.isEmpty() -> PageNote(state.empty ?: "This checkout has no commits yet.", title = "No commit history")
                else -> HistoryList(state, onEvent)
            }
        }
    }
}

@Composable
private fun HistoryList(state: HistoryUiState, onEvent: (HistoryEvent) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        items(state.rows, key = { "commit:${it.hash}" }) { row -> CommitRow(row) { onEvent(HistoryEvent.Open(row.hash)) } }
        state.footer?.let { item(key = "footer") { RowNote(it) } }
        if (state.canLoadMore) {
            item(key = "more") {
                TroupeButton(
                    text = "Load more",
                    onClick = { onEvent(HistoryEvent.LoadMore) },
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp),
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Phone,
                    enabled = !state.loading,
                )
            }
        }
    }
}

@Composable
private fun CommitRow(row: CommitRowUi, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val label = buildList {
        add(row.subject)
        add(row.author)
        add("commit ${row.shortHash}")
        add(row.time)
        if (row.refs.isNotEmpty()) add(row.refs.joinToString(", "))
        if (row.isHead) add("current")
    }.joinToString(", ")
    ListRow(
        title = row.subject,
        onClick = onOpen,
        modifier = Modifier.semantics { contentDescription = label },
        mark = RowMark.Dot(if (row.isHead) colors.foreground else colors.mutedForeground.copy(alpha = 0.5f)),
        meta = row.time,
        strong = row.refs.firstOrNull(),
        quiet = "${row.author} · ${row.shortHash}",
    )
}
