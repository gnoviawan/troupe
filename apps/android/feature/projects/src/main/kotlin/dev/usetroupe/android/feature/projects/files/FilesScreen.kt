package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.MetaDot
import dev.usetroupe.android.feature.projects.shell.ProjectChip
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.ShellLargeTitle
import dev.usetroupe.android.feature.projects.shell.ShellText

/**
 * The Files tab root (mockups `f-files`, `f-changes`): the project chip and ⋯, the large title,
 * the `Files | Changes n` segment, then the folder or the working tree. On Changes the commit box
 * sits above the tab bar. Sheets and the delete confirm draw over the screen, topmost last, so
 * system back closes the topmost one first.
 */
@Composable
fun FilesScreen(
    state: FilesUiState,
    project: ProjectEntry?,
    onEvent: (FilesEvent) -> Unit,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    // The ⋯ menu is a transient view choice with no effect outside this screen.
    var menuOpen by remember { mutableStateOf(false) }
    val tree = state.tree
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .imePadding(),
        ) {
            FilesAppBar(
                project = project,
                onProjects = { onEvent(FilesEvent.OpenProjects) },
                onMore = { menuOpen = true },
            )
            ShellLargeTitle("Files")
            FilesSegments(
                current = state.segment,
                changeCount = state.changeCount,
                onSelect = { onEvent(FilesEvent.Segment(it)) },
            )
            state.readOnlyReason?.let { FilesNote(text = it, icon = TroupeIcons.Lock) }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (state.segment) {
                    FilesSegment.Files -> FilesTree(tree = tree, readOnly = state.readOnly, onEvent = onEvent)
                    FilesSegment.Changes -> ChangesList(changes = state.changes, readOnly = state.readOnly, onEvent = onEvent)
                }
            }
            state.notice?.let { FilesNote(text = it) }
            if (state.segment == FilesSegment.Changes && state.changes.phase == LoadPhase.Ready) {
                CommitBox(changes = state.changes, readOnly = state.readOnly, onEvent = onEvent)
            }
            HiddenWhileTyping(tabBar)
        }
        SheetHost(menuOpen.takeIf { it }) {
            FilesMenuSheet(readOnly = state.readOnly, onDismiss = { menuOpen = false }, onEvent = onEvent)
        }
        SheetHost(tree.actions.takeIf { tree.confirmDelete == null }) { actions ->
            FileActionsSheet(
                row = actions,
                copied = tree.copiedPath == actions.path,
                readOnly = state.readOnly,
                onEvent = onEvent,
            )
        }
        SheetHost(state.changes.branchSheet) { sheet ->
            BranchSheet(sheet = sheet, busy = state.changes.busy, readOnly = state.readOnly, onEvent = onEvent)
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
private fun FilesAppBar(project: ProjectEntry?, onProjects: () -> Unit, onMore: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(start = 16.dp, end = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ProjectChip(project = project, onClick = onProjects)
        Spacer(Modifier.weight(1f))
        TroupeIconButton(
            icon = TroupeIcons.MoreHorizontal,
            contentDescription = "More file actions",
            onClick = onMore,
            iconSize = 20.dp,
            tint = TroupeTheme.colors.secondaryForeground,
        )
    }
}

/** `.seg2`: two equal segments on a `muted` well; the current one wears the keycap. */
@Composable
private fun FilesSegments(current: FilesSegment, changeCount: Int, onSelect: (FilesSegment) -> Unit) {
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, bottom = 10.dp)
            .fillMaxWidth()
            .background(TroupeTheme.colors.muted, RoundedCornerShape(12.dp))
            .padding(horizontal = 3.dp)
            .selectableGroup(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SegmentTab(
            label = "Files",
            a11yLabel = "Files",
            selected = current == FilesSegment.Files,
            count = 0,
            onClick = { onSelect(FilesSegment.Files) },
        )
        Spacer(Modifier.width(2.dp))
        SegmentTab(
            label = "Changes",
            a11yLabel = when (changeCount) {
                0 -> "Changes"
                1 -> "Changes, 1 changed file"
                else -> "Changes, $changeCount changed files"
            },
            selected = current == FilesSegment.Changes,
            count = changeCount,
            onClick = { onSelect(FilesSegment.Changes) },
        )
    }
}

@Composable
private fun RowScope.SegmentTab(label: String, a11yLabel: String, selected: Boolean, count: Int, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(9.dp)
    Box(
        Modifier
            .weight(1f)
            .heightIn(min = TroupeTouch.Target)
            .clickable(interactionSource = null, indication = null, role = Role.Tab, onClick = onClick)
            .semantics {
                contentDescription = a11yLabel
                this.selected = selected
            }
            .padding(vertical = 3.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 42.dp)
                .then(if (selected) Modifier.keycap(shape) else Modifier)
                .padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = label,
                style = ShellText.chipOn,
                color = if (selected) colors.foreground else colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (count > 0) CountBadge(count)
        }
    }
}

/** `.cbadge`: the one blue count on the screen. */
@Composable
private fun CountBadge(count: Int) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .heightIn(min = 18.dp)
            .widthIn(min = 18.dp)
            .background(colors.primaryFill, RoundedCornerShape(9.dp))
            .padding(horizontal = 5.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text = count.toString(), style = FilesText.badge, color = colors.primaryForeground, maxLines = 1)
    }
}

/** ⋯: new entries in this folder and the project's history. */
@Composable
private fun FilesMenuSheet(readOnly: Boolean, onDismiss: () -> Unit, onEvent: (FilesEvent) -> Unit) {
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = "Files", bodySpacing = 10.dp) {
        SheetGroup {
            SheetRow(
                title = "New file",
                icon = TroupeIcons.FilePlus,
                enabled = !readOnly,
                onClick = {
                    onDismiss()
                    onEvent(FilesEvent.StartCreate(NewEntry.File))
                },
            )
            SheetRow(
                title = "New folder",
                icon = TroupeIcons.FolderPlus,
                enabled = !readOnly,
                onClick = {
                    onDismiss()
                    onEvent(FilesEvent.StartCreate(NewEntry.Folder))
                },
            )
        }
        SheetGroup {
            SheetRow(
                title = "Git history",
                icon = TroupeIcons.History,
                onClick = {
                    onDismiss()
                    onEvent(FilesEvent.History)
                },
            )
        }
    }
}

/** Text roles the Files tab adds to [ShellText]. */
internal object FilesText {
    val badge: TextStyle = ShellText.badge.copy(fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
    val metaNumeric: TextStyle = ShellText.meta.copy(fontFeatureSettings = INTER_NUMERIC_FEATURES)
    val chipNumeric: TextStyle = ShellText.chip.copy(fontFeatureSettings = INTER_NUMERIC_FEATURES)
}

/** A git word in the diff colours: added is green, a changed file is `diff-modified`, a deletion destructive. */
internal fun GitWord.ink(colors: TroupeColors): Color = when (this) {
    GitWord.Added, GitWord.Untracked -> colors.diffAddedForeground
    GitWord.Modified, GitWord.Renamed -> colors.diffModified
    GitWord.Deleted -> colors.destructive
}

private val CodeExtensions = setOf(
    "kt", "kts", "java", "ts", "tsx", "js", "jsx", "mjs", "cjs", "rs", "go", "py", "rb", "swift",
    "c", "h", "cc", "cpp", "hpp", "cs", "php", "sh", "json", "toml", "yaml", "yml", "xml", "html", "vue", "svelte",
)

internal fun fileIcon(name: String, isDirectory: Boolean): ImageVector = when {
    isDirectory -> TroupeIcons.Folder
    name.substringAfterLast('.', "").lowercase() in CodeExtensions -> TroupeIcons.FileCode
    else -> TroupeIcons.File
}

/** `.f-gl`: a 32dp slot with a 21dp glyph. */
@Composable
internal fun FileGlyph(icon: ImageVector, tint: Color) {
    Box(Modifier.size(32.dp), contentAlignment = Alignment.Center) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(21.dp))
    }
}

/** `+a −r` in the diff colours, after a dimmed dot. Nothing when both are zero. */
@Composable
internal fun DiffCounts(added: Int, removed: Int) {
    if (added == 0 && removed == 0) return
    val colors = TroupeTheme.colors
    MetaDot()
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (added > 0) Text(text = "+$added", style = FilesText.metaNumeric, color = colors.diffAddedForeground, maxLines = 1)
        if (removed > 0) Text(text = "−$removed", style = FilesText.metaNumeric, color = colors.destructive, maxLines = 1)
    }
}

internal fun diffWords(added: Int, removed: Int): String = buildList {
    if (added > 0) add("$added lines added")
    if (removed > 0) add("$removed lines removed")
}.joinToString(", ")

/** A muted line across the screen: the read-only reason, a notice after an action. */
@Composable
internal fun FilesNote(text: String, icon: ImageVector? = null) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        Text(text = text, style = ShellText.meta, color = colors.mutedForeground, modifier = Modifier.weight(1f))
    }
}

/** The muted spinner in the middle of the free space while a folder or the status loads. */
@Composable
internal fun FilesLoading() {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        TroupeSpinner(size = 20.dp, tint = TroupeTheme.colors.mutedForeground)
    }
}

/** What went wrong, in words, and Retry. */
@Composable
internal fun FilesFailed(message: String, onRetry: () -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxSize()
            .padding(horizontal = 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
            Text(text = "Failed", style = ShellText.rowTitle, color = colors.destructive, maxLines = 1)
        }
        Text(text = message, style = TroupeTheme.typography.body, color = colors.mutedForeground, textAlign = TextAlign.Center)
        TroupeButton(
            text = "Retry",
            onClick = onRetry,
            variant = TroupeButtonVariant.Secondary,
            leadingIcon = TroupeIcons.RefreshCw,
        )
    }
}
