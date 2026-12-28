package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.feature.chat.work.BackTopBar
import dev.usetroupe.android.feature.chat.work.DiffRows
import dev.usetroupe.android.feature.chat.work.chevronAngle
import dev.usetroupe.android.feature.chat.work.diffStatText
import dev.usetroupe.android.feature.chat.work.plural
import dev.usetroupe.android.feature.chat.work.pressFill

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
        BackTopBar(title = "Commit", subtitle = state.subtitle, onBack = { onEvent(CommitEvent.Back) })
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                state.error != null -> GitError(state.error)
                state.loading && state.subject.isEmpty() -> GitLoading("Loading commit")
                else -> CommitBody(state, onEvent)
            }
        }
    }
}

@Composable
private fun CommitBody(state: CommitUiState, onEvent: (CommitEvent) -> Unit) {
    val colors = TroupeTheme.colors
    LazyColumn(Modifier.fillMaxSize()) {
        item(key = "subject") {
            Text(
                state.subject,
                style = GitText.subject,
                color = colors.foreground,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 6.dp)
                    .semantics { heading() },
            )
        }
        if (state.body.isNotBlank()) {
            item(key = "body") {
                Text(
                    state.body,
                    style = GitText.body,
                    color = colors.secondaryForeground,
                    modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
                )
            }
        }
        item(key = "meta") { MetaCard(state, onEvent) }
        item(key = "files-label") {
            GitSectionLabel("${plural(state.files.size, "file")} changed") {
                diffStatText(state.added, state.removed)?.let { Text(it, style = GitText.stat, maxLines = 1) }
            }
        }
        itemsIndexed(state.files, key = { _, file -> "file:${file.path}" }) { index, file ->
            FileRow(
                file = file,
                state = state,
                first = index == 0,
                last = index == state.files.lastIndex,
                onEvent = onEvent,
            )
        }
        if (state.filesTruncated) {
            item(key = "files-truncated") {
                Text(
                    "Showing the first ${plural(state.files.size, "file")}. Open the commit on your computer for the rest.",
                    style = GitText.meta,
                    color = colors.mutedForeground,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
                )
            }
        }
        item(key = "end") { Spacer(Modifier.height(16.dp)) }
    }
}

/** Initials for the author circle: the first letter of the first two words. */
private fun initials(name: String): String =
    name.split(' ', '.', '-', '_').filter { it.isNotEmpty() }.take(2).joinToString("") { it.first().uppercase() }.ifEmpty { "?" }

/** Who committed it and when, then the hash row with its parent and copy. */
@Composable
private fun MetaCard(state: CommitUiState, onEvent: (CommitEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(Modifier.padding(horizontal = 12.dp).fillMaxWidth().cardSegment()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp)
                .semantics(mergeDescendants = true) { contentDescription = "${state.author}, committed ${state.time}" }
                .padding(start = 14.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(32.dp).background(colors.secondary, TroupeRadii.Full), contentAlignment = Alignment.Center) {
                Text(
                    initials(state.author),
                    style = GitText.time.copy(fontWeight = FontWeight.Bold),
                    color = colors.secondaryForeground,
                    maxLines = 1,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }
            Column(Modifier.weight(1f)) {
                Text(state.author, style = GitText.rowTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("Committed · ${state.time}", style = GitText.meta, color = colors.mutedForeground, maxLines = 1)
            }
        }
        HashRow(state, onEvent)
    }
}

@Composable
private fun HashRow(state: CommitUiState, onEvent: (CommitEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val parent = state.parent
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border, TroupeHairline.Thin, startInset = 58.dp)
            .heightIn(min = 56.dp)
            .padding(end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 56.dp)
                .then(
                    if (parent == null) {
                        Modifier.semantics(mergeDescendants = true) { contentDescription = "Commit ${state.shortHash}" }
                    } else {
                        Modifier
                            .background(pressFill(interaction))
                            .clickable(interactionSource = interaction, indication = null, role = Role.Button) {
                                onEvent(CommitEvent.OpenParent(parent))
                            }
                            .semantics(mergeDescendants = true) {
                                contentDescription = "Commit ${state.shortHash}, parent ${parent.take(7)}. Opens the parent commit"
                            }
                    },
                )
                .padding(start = 14.dp, top = 6.dp, bottom = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GitGlyph(TroupeIcons.GitCommitHorizontal)
            Column(Modifier.weight(1f)) {
                Text(state.shortHash, style = GitText.hashLarge, color = colors.foreground, maxLines = 1)
                if (parent != null) {
                    Text(
                        buildAnnotatedString {
                            append("Parent ")
                            withStyle(SpanStyle(fontFamily = GitText.hash.fontFamily)) { append(parent.take(7)) }
                        },
                        style = GitText.meta,
                        color = colors.mutedForeground,
                        maxLines = 1,
                    )
                }
            }
        }
        Box(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
            TroupeIconButton(
                icon = if (state.copied) TroupeIcons.Check else TroupeIcons.Copy,
                contentDescription = if (state.copied) "Hash copied" else "Copy commit hash",
                onClick = { onEvent(CommitEvent.CopyHash) },
                size = 48.dp,
                tint = colors.secondaryForeground,
            )
        }
    }
}

/**
 * One changed file: glyph, name, "Status · folder", counts (or "binary"), and a chevron that turns
 * when the file is open. The open file's diff, or its note, sits in the same card slice with an
 * "Open full screen" row under it.
 */
@Composable
private fun FileRow(file: CommitFileUi, state: CommitUiState, first: Boolean, last: Boolean, onEvent: (CommitEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val open = state.expanded == file.path
    val interaction = remember { MutableInteractionSource() }
    val folder = folderLabel(file.dir)
    val counts = file.added?.let { "$it added, ${file.removed ?: 0} removed" } ?: "binary"
    Column(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .cardSegment(first, last)
            .then(if (first) Modifier else Modifier.hairlineTop(colors.border, TroupeHairline.Thin, startInset = 58.dp)),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .background(pressFill(interaction))
                .clickable(interactionSource = interaction, indication = null, role = Role.Button) {
                    onEvent(CommitEvent.Toggle(file.path))
                }
                .semantics(mergeDescendants = true) {
                    contentDescription = "${file.name}, ${file.status.label}, $folder, $counts"
                    stateDescription = if (open) "Expanded" else "Collapsed"
                }
                .heightIn(min = 60.dp)
                .padding(start = 14.dp, end = 14.dp, top = 10.dp, bottom = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GitGlyph(TroupeIcons.FileText)
            Column(Modifier.weight(1f)) {
                Text(file.name, style = GitText.rowTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(file.status.label, style = GitText.meta, color = statusInk(file.status), maxLines = 1)
                    GitMetaDot()
                    Text(folder, style = GitText.meta, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            val stat = file.added?.let { diffStatText(it, file.removed ?: 0, alwaysShowAdded = true) }
            if (stat != null) {
                Text(stat, style = GitText.stat, maxLines = 1)
            } else {
                Text("binary", style = GitText.stat, color = colors.mutedForeground, maxLines = 1)
            }
            Icon(
                TroupeIcons.ChevronRight,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(16.dp).rotate(chevronAngle(open)),
            )
        }
        if (open) {
            ExpandedDiff(state)
            OpenFullRow(onClick = { onEvent(CommitEvent.OpenFull(file.path)) })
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
        Text(
            note,
            style = GitText.meta,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp),
        )
    }
}

@Composable
private fun OpenFullRow(onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border, TroupeHairline.Thin)
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Maximize2, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
        Text("Open full screen", style = GitText.action, color = colors.secondaryForeground, maxLines = 1)
    }
}
