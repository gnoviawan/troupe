package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.feature.chat.work.pressFill

/**
 * Git history of the project's checkout (mockup `f-history`): newest first, one dot per commit on
 * a slim rail, branch labels at the right, and every row opens the commit. System back is the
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
        GitTopBar(
            title = state.title,
            subtitle = state.subtitle,
            onBack = { onEvent(HistoryEvent.Back) },
            action = {
                TroupeIconButton(
                    icon = if (state.searching) TroupeIcons.X else TroupeIcons.Search,
                    contentDescription = if (state.searching) "Close search" else "Search history",
                    onClick = { onEvent(HistoryEvent.ToggleSearch(!state.searching)) },
                    size = 48.dp,
                    tint = colors.secondaryForeground,
                )
            },
        )
        if (state.searching) {
            GitSearchField(
                value = state.query,
                onValueChange = { onEvent(HistoryEvent.Query(it)) },
                placeholder = "Filter by message, author or hash",
                label = "Filter history",
                autoFocus = true,
                modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp),
            )
        }
        ScopeSegment(state.scope, onEvent)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                state.error != null -> GitError(state.error)
                state.loading && state.rows.isEmpty() -> GitLoading("Loading history")
                state.rows.isEmpty() -> GitNote(state.empty ?: "This checkout has no commits yet.", title = "No commit history")
                else -> HistoryList(state, onEvent)
            }
        }
    }
}

/** "This branch | All branches": pick one, the picked half on the 10% foreground fill. */
@Composable
private fun ScopeSegment(scope: HistoryScope, onEvent: (HistoryEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 10.dp)
            .background(colors.muted, RoundedCornerShape(12.dp))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        listOf(HistoryScope.ThisBranch to "This branch", HistoryScope.AllBranches to "All branches").forEach { (value, label) ->
            val on = value == scope
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = 42.dp)
                    .background(if (on) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f), RoundedCornerShape(9.dp))
                    .clickable(interactionSource = null, indication = null, role = Role.Tab) { onEvent(HistoryEvent.Scope(value)) }
                    .semantics { selected = on },
                contentAlignment = Alignment.Center,
            ) {
                Text(label, style = GitText.chipOn, color = if (on) colors.foreground else colors.mutedForeground, maxLines = 1)
            }
        }
    }
}

@Composable
private fun HistoryList(state: HistoryUiState, onEvent: (HistoryEvent) -> Unit) {
    val colors = TroupeTheme.colors
    LazyColumn(Modifier.fillMaxSize()) {
        itemsIndexed(state.rows, key = { _, row -> row.hash }) { index, row ->
            CommitRow(
                row = row,
                first = index == 0,
                last = index == state.rows.lastIndex,
                onOpen = { onEvent(HistoryEvent.Open(row.hash)) },
            )
        }
        if (state.footer != null || state.canLoadMore) {
            item(key = "footer") {
                Row(
                    Modifier.fillMaxWidth().padding(start = 20.dp, end = 16.dp, top = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        state.footer.orEmpty(),
                        style = GitText.meta,
                        color = colors.mutedForeground,
                        modifier = Modifier.weight(1f),
                    )
                    if (state.canLoadMore) {
                        TroupeButton(
                            text = "Load more",
                            onClick = { onEvent(HistoryEvent.LoadMore) },
                            variant = TroupeButtonVariant.Secondary,
                            size = TroupeButtonSize.Touch,
                            enabled = !state.loading,
                        )
                    }
                }
            }
        }
        item(key = "end") { Spacer(Modifier.height(16.dp)) }
    }
}

/**
 * One commit: a 24dp rail cell (the head a filled foreground dot, the rest muted dots on a 1dp
 * line), the subject, "author · hash", and at the end the first branch label over the time.
 */
@Composable
private fun CommitRow(row: CommitRowUi, first: Boolean, last: Boolean, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val rail = colors.mutedForeground.copy(alpha = 0.75f)
    val head = colors.foreground
    val ref = row.refs.firstOrNull()
    val label = buildList {
        add(row.subject)
        add(row.author)
        add("commit ${row.shortHash}")
        add(row.time)
        if (row.refs.isNotEmpty()) add(row.refs.joinToString(", "))
        if (row.isHead) add("current")
    }.joinToString(", ")
    Row(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .cardSegment(first, last)
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onOpen)
            .semantics(mergeDescendants = true) { contentDescription = label }
            .then(if (first) Modifier else Modifier.hairlineTop(colors.border, TroupeHairline.Thin, startInset = 44.dp))
            .drawBehind {
                val x = 18.dp.toPx()
                val cy = size.height / 2f
                val stroke = 1.dp.toPx()
                drawLine(rail, Offset(x, if (first) cy else 0f), Offset(x, if (last) cy else size.height), stroke)
                if (row.isHead) drawCircle(head, 4.5.dp.toPx(), Offset(x, cy)) else drawCircle(rail, 4.dp.toPx(), Offset(x, cy))
            }
            .heightIn(min = 62.dp)
            .padding(start = 10.dp, end = 14.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Spacer(Modifier.width(24.dp))
        Column(Modifier.weight(1f)) {
            Text(row.subject, style = GitText.rowTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    row.author,
                    style = GitText.meta,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                GitMetaDot()
                Text(row.shortHash, style = GitText.hash, color = colors.mutedForeground, maxLines = 1)
            }
        }
        Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (ref != null) RefPill(ref)
            Text(row.time, style = GitText.time, color = colors.mutedForeground, maxLines = 1)
        }
    }
}

/** `.f-ref`: a branch or tag label, outlined, never filled. */
@Composable
private fun RefPill(text: String) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(6.dp)
    Text(
        text,
        style = GitText.pill,
        color = colors.secondaryForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .padding(horizontal = 6.dp, vertical = 2.dp),
    )
}
