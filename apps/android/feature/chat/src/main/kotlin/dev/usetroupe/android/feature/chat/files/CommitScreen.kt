package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.feature.chat.work.DiffRows
import dev.usetroupe.android.feature.chat.work.chevronAngle
import dev.usetroupe.android.feature.chat.work.diffStatText
import dev.usetroupe.android.feature.chat.work.plural

/**
 * One commit (mockup `f-commit`): subject and body, who committed it and when, the hash with copy
 * and its parent, and every file with its counts. A file expands in place to a short diff.
 * System back is the navigation stack's; the arrow is the only [CommitEvent.Back].
 */
@Composable
fun CommitScreen(state: CommitUiState, onEvent: (CommitEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding()
            .navigationBarsPadding()
            .testTag("git-commit"),
    ) {
        PageHeader(title = "Commit", onBack = { onEvent(CommitEvent.Back) }, line = state.subtitle)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                state.error != null -> PageNote(state.error, live = true)
                state.loading && state.subject.isEmpty() -> PageLoading("Loading commit")
                else -> CommitBody(state, onEvent)
            }
        }
    }
}

@Composable
private fun CommitBody(state: CommitUiState, onEvent: (CommitEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item(key = "subject") {
            Text(
                state.subject,
                style = type.sheetHeading,
                color = colors.foreground,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 10.dp, bottom = 6.dp)
                    .semantics { heading() },
            )
        }
        if (state.body.isNotBlank()) {
            item(key = "body") {
                Text(
                    state.body,
                    style = type.body,
                    color = colors.secondaryForeground,
                    modifier = Modifier.fillMaxWidth().padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, bottom = 10.dp),
                )
            }
        }
        item(key = "author") { SheetRow(state.author, subtitle = "Committed · ${state.time}", icon = TroupeIcons.User) }
        item(key = "hash") { HashRow(state, onEvent) }
        item(key = "files-label") {
            Row(Modifier.fillMaxWidth().padding(end = TroupeLayout.RowEnd), verticalAlignment = Alignment.CenterVertically) {
                SectionLabel("${plural(state.files.size, "file")} changed", Modifier.weight(1f))
                diffStatText(state.added, state.removed)?.let { Text(it, style = type.meta, maxLines = 1, modifier = Modifier.padding(top = 15.dp)) }
            }
        }
        items(state.files, key = { "file:${it.path}" }) { file -> FileRow(file, state, onEvent) }
        if (state.filesTruncated) {
            item(key = "files-truncated") {
                RowNote("Showing the first ${plural(state.files.size, "file")}. Open the commit on your computer for the rest.")
            }
        }
    }
}

/** The hash with copy; a tap on the row opens the parent. */
@Composable
private fun HashRow(state: CommitUiState, onEvent: (CommitEvent) -> Unit) {
    val parent = state.parent
    SheetRow(
        title = "Commit ${state.shortHash}",
        modifier = if (parent == null) {
            Modifier
        } else {
            Modifier.semantics { contentDescription = "Commit ${state.shortHash}, parent ${parent.take(7)}. Opens the parent commit" }
        },
        subtitle = parent?.let { "Parent ${it.take(7)}" },
        icon = TroupeIcons.GitCommitHorizontal,
        end = {
            Box(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
                HeaderAction(
                    if (state.copied) TroupeIcons.Check else TroupeIcons.Copy,
                    if (state.copied) "Hash copied" else "Copy commit hash",
                    { onEvent(CommitEvent.CopyHash) },
                )
            }
        },
        onClick = parent?.let { { onEvent(CommitEvent.OpenParent(it)) } },
    )
}

/** One changed file. A tap opens its diff, or its note, in place with "Open full screen" under it. */
@Composable
private fun FileRow(file: CommitFileUi, state: CommitUiState, onEvent: (CommitEvent) -> Unit) {
    val open = state.expanded == file.path
    val folder = folderLabel(file.dir)
    val counts = file.added?.let { "$it added, ${file.removed ?: 0} removed" } ?: "binary"
    Column {
        ListRow(
            title = file.name,
            onClick = { onEvent(CommitEvent.Toggle(file.path)) },
            modifier = Modifier.semantics {
                contentDescription = "${file.name}, ${file.status.label}, $folder, $counts"
                stateDescription = if (open) "Expanded" else "Collapsed"
            },
            meta = file.added?.let { diffStatText(it, file.removed ?: 0, alwaysShowAdded = true) } ?: "binary",
            quiet = statusFirst(file.status, folder),
            trailing = {
                Icon(
                    TroupeIcons.ChevronRight,
                    contentDescription = null,
                    tint = TroupeTheme.colors.mutedForeground,
                    modifier = Modifier.size(16.dp).align(Alignment.CenterVertically).rotate(chevronAngle(open)),
                )
            },
        )
        if (open) {
            ExpandedDiff(state)
            SheetRow("Open full screen", icon = TroupeIcons.Maximize2) { onEvent(CommitEvent.OpenFull(file.path)) }
        }
    }
}

@Composable
private fun ExpandedDiff(state: CommitUiState) {
    val lines = state.expandedLines
    val note = state.expandedNote
    if (lines == null && note == null) {
        Box(Modifier.fillMaxWidth().heightIn(min = 48.dp), contentAlignment = Alignment.Center) {
            TroupeSpinner(size = 16.dp, modifier = Modifier.semantics { contentDescription = "Loading diff" })
        }
    }
    if (lines != null) {
        Column(Modifier.fillMaxWidth().padding(bottom = 6.dp)) { DiffRows(lines) }
    }
    if (note != null) {
        RowNote(note)
    }
}
