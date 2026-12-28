package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeToast
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.ScopeHeader
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ScopeUi

/**
 * The Files tab root (mockup `t-files`, `t-push`, `t-files2`): the header with search and the menu,
 * `Changes | All files`, then the changed files with the commit box in the composer's place, or one
 * folder. Sheets and the delete confirm draw over the screen, topmost last, so system back closes the
 * topmost one first.
 */
@Composable
fun FilesScreen(
    state: FilesUiState,
    scope: ScopeUi,
    onEvent: (FilesEvent) -> Unit,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    // The menu is a passing choice with no effect outside this screen.
    var menuOpen by remember { mutableStateOf(false) }
    val tree = state.tree
    val computer = scope.computer ?: "the computer"
    val off = "This phone can only look".takeIf { state.readOnlyReason != null } ?: "When $computer is back".takeIf { state.away }
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding().imePadding()) {
            ScopeHeader(
                state.changes.branchLine?.let { scope.copy(branch = it) } ?: scope,
                onOpen = { onEvent(FilesEvent.OpenProjects) },
            ) {
                HeaderAction(TroupeIcons.Search, "Search files", onClick = { onEvent(FilesEvent.Search) })
                HeaderAction(TroupeIcons.MoreHorizontal, "More for files", onClick = { menuOpen = true })
            }
            Segment<FilesSegment?>(
                options = listOf(
                    SegmentOption(FilesSegment.Changes, "Changes", state.changeCount.takeIf { it > 0 }),
                    SegmentOption(FilesSegment.Files, "All files"),
                ),
                selected = state.segment,
                onSelect = { picked -> picked?.let { onEvent(FilesEvent.Segment(it)) } },
                label = "What to show",
                modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 6.dp),
            )
            Box(Modifier.weight(1f).fillMaxWidth()) {
                val phase = if (state.segment == FilesSegment.Changes) state.changes.phase else tree.phase
                when {
                    state.away && phase == LoadPhase.Loading && scope.link == ScopeLink.Connecting -> FilesLoading()
                    state.away && phase != LoadPhase.Ready && scope.computer != null -> FilesEmpty("Nothing to show yet", "The files show here when $computer is back.")
                    state.segment == null -> if (phase == LoadPhase.NoProject) FilesTree(tree, state.canWrite, onEvent) else FilesLoading()
                    state.segment == FilesSegment.Changes -> ChangesList(state.changes, state.canWrite, computer, onEvent)
                    else -> FilesTree(tree, state.canWrite, onEvent)
                }
                // The list goes under the box at the bottom, as it does under the composer.
                Box(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .height(32.dp)
                        .background(Brush.verticalGradient(listOf(colors.background.copy(alpha = 0f), colors.background))),
                )
                TroupeToast(
                    toast = state.toast,
                    onGone = { onEvent(FilesEvent.ToastGone) },
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp),
                )
            }
            if (state.segment == FilesSegment.Changes) {
                CommitDock(
                    changes = state.changes,
                    canWrite = state.canWrite,
                    hold = state.readOnlyReason ?: "You can commit and push when $computer is back.".takeIf { state.away },
                    fixed = state.readOnlyReason != null,
                    onEvent = onEvent,
                )
            } else {
                val note = state.notice ?: state.readOnlyReason ?: "You can open and change files when $computer is back.".takeIf { state.away && tree.phase == LoadPhase.Ready }
                note?.let { FilesNote(it) }
            }
            HiddenWhileTyping(tabBar)
        }
        SheetHost(menuOpen.takeIf { it }) {
            FilesMenuSheet(state = state, off = off, onDismiss = { menuOpen = false }, onEvent = onEvent)
        }
        SheetHost(tree.actions.takeIf { tree.confirmDelete == null }) { actions ->
            FileActionsSheet(
                row = actions,
                copied = tree.copiedPath == actions.path,
                off = off,
                onEvent = onEvent,
            )
        }
        SheetHost(state.changes.branchSheet) { sheet ->
            BranchSheet(sheet = sheet, busy = state.changes.busy, off = off, onEvent = onEvent)
        }
        SheetHost(tree.confirmDelete) { DeleteConfirm(row = it, onEvent = onEvent) }
    }
}

/** Reads the keyboard in its own scope; the tab bar steps aside while a field is typing. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HiddenWhileTyping(content: @Composable () -> Unit) {
    if (!WindowInsets.isImeVisible) content()
}

@Composable
private fun FilesMenuSheet(state: FilesUiState, off: String?, onDismiss: () -> Unit, onEvent: (FilesEvent) -> Unit) {
    val hasGit = state.changes.phase == LoadPhase.Ready
    fun pick(event: FilesEvent) {
        onDismiss()
        onEvent(event)
    }
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = "Files", bodyPadding = PaddingValues(0.dp), bodySpacing = 0.dp) {
        if (hasGit) {
            SheetRow(
                title = "Switch branch",
                icon = TroupeIcons.GitBranch,
                value = state.changes.branch,
                enabled = off == null,
                reason = off,
                onClick = { pick(FilesEvent.BranchSheet(true)) },
            )
            SheetRow(title = "Git history", icon = TroupeIcons.History, onClick = { pick(FilesEvent.History) })
        }
        SheetRow(
            title = "New file",
            icon = TroupeIcons.FilePlus,
            enabled = off == null,
            reason = off,
            onClick = { pick(FilesEvent.StartCreate(NewEntry.File)) },
        )
        SheetRow(
            title = "New folder",
            icon = TroupeIcons.FolderPlus,
            enabled = off == null,
            reason = off,
            onClick = { pick(FilesEvent.StartCreate(NewEntry.Folder)) },
        )
    }
}

/** Added is green, a changed file is `diff-modified`, a deletion destructive (`docs/design/status.md`). */
internal fun GitWord.ink(colors: TroupeColors): Color = when (this) {
    GitWord.Added, GitWord.Untracked -> colors.diffAddedForeground
    GitWord.Modified, GitWord.Renamed -> colors.diffModified
    GitWord.Deleted -> colors.destructive
}

/** `+a −r` in the diff colours, null when both are zero. */
internal fun diffCounts(added: Int, removed: Int, colors: TroupeColors): AnnotatedString? {
    if (added == 0 && removed == 0) return null
    return buildAnnotatedString {
        if (added > 0) withStyle(SpanStyle(color = colors.diffAddedForeground)) { append("+$added") }
        if (added > 0 && removed > 0) append(" ")
        if (removed > 0) withStyle(SpanStyle(color = colors.destructive)) { append("−$removed") }
    }
}

internal fun diffWords(added: Int, removed: Int): String = buildList {
    if (added > 0) add("$added lines added")
    if (removed > 0) add("$removed lines removed")
}.joinToString(", ")

/** One line over the tab bar: why nothing can be changed, or what went wrong. */
@Composable
internal fun FilesNote(text: String) {
    Text(
        text = text,
        style = TroupeTheme.typography.listSecond,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 6.dp, bottom = 10.dp),
    )
}

/** The muted spinner in the middle of the free space while a folder or the status loads. */
@Composable
internal fun FilesLoading() {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        TroupeSpinner(size = 20.dp, tint = TroupeTheme.colors.mutedForeground)
    }
}

/** `.mt`: nothing to list, in a few words. */
@Composable
internal fun FilesEmpty(title: String, text: String?) {
    val type = TroupeTheme.typography
    val colors = TroupeTheme.colors
    Column(
        Modifier.fillMaxSize().padding(start = 40.dp, end = 40.dp, top = 120.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = type.cardTitle, color = colors.foreground, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
        if (text != null) Text(text, style = type.listTitle.copy(fontWeight = FontWeight.Normal), color = colors.mutedForeground, textAlign = TextAlign.Center)
    }
}

/** What went wrong, in words, and Retry. */
@Composable
internal fun FilesFailed(message: String, onRetry: () -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier.fillMaxSize().padding(horizontal = 40.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(TroupeIcons.AlertCircle, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(16.dp))
            Text("Failed", style = TroupeTheme.typography.cardTitle, color = colors.destructive)
        }
        Text(message, style = TroupeTheme.typography.body, color = colors.mutedForeground, textAlign = TextAlign.Center)
        TroupeButton("Try again", onClick = onRetry, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
    }
}
