package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

private const val NEW_WORKTREE_VIEW = "new-worktree"

/** Where the chat starts: the project chip's sheet ("Start in") and the branch chip's ("Work on", `c-branch`). */
@Composable
internal fun PlaceSheets(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    val close = { onEvent(LauncherEvent.CloseSheet) }
    TroupeMobileSheet(
        visible = state.sheet == LauncherSheet.Projects,
        onDismissRequest = close,
        title = "Start in",
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) { StartIn(state, onEvent) }

    val workspace = state.workspace
    val visible = state.sheet == LauncherSheet.Workspace && workspace != null
    var making by rememberSaveable { mutableStateOf(false) }
    // Opening starts on the first page. Not when it closes: the page would go back while the sheet leaves.
    // Kept, so that a sheet that is still open after a rotation stays on its page.
    var open by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(visible) {
        if (visible && !open) making = false
        open = visible
    }
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = close,
        title = if (making) "New worktree" else "Work on",
        path = if (making) listOf(NEW_WORKTREE_VIEW) else emptyList(),
        onBack = { making = false },
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        footer = if (!making) {
            null
        } else {
            { TroupeButton("Use new worktree", { onEvent(LauncherEvent.UseNewWorktree) }, Modifier.fillMaxWidth(), size = TroupeButtonSize.Phone) }
        },
    ) { view ->
        when {
            workspace == null -> Unit
            view == NEW_WORKTREE_VIEW -> NewWorktree(workspace, onEvent)
            else -> WorkOn(workspace, state.computerName, onEvent, onMake = { making = true })
        }
    }
}

@Composable
private fun StartIn(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    val colors = TroupeTheme.colors
    state.projects.forEach { project ->
        key(project.id) {
            SheetRow(
                title = project.name,
                subtitle = project.branch ?: " ".takeIf { project.branchComing },
                leading = { RowTile { Text(project.letter, style = TroupeTheme.typography.control, color = colors.secondaryForeground) } },
                selected = project.id == state.projectId,
                onClick = { onEvent(LauncherEvent.PickProject(project.id)) },
            )
        }
    }
    if (state.projects.isEmpty()) RowNote("No projects yet. Add them in Troupe on ${state.computerName ?: "your computer"}.")
    SheetRow(
        title = "Quick chat",
        subtitle = "No project, just a question",
        leading = { RowTile { Icon(TroupeIcons.Chat, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(17.dp)) } },
        selected = state.projectId == null,
        onClick = { onEvent(LauncherEvent.PickProject(null)) },
    )
}

@Composable
private fun WorkOn(workspace: LauncherWorkspace, computerName: String?, onEvent: (LauncherEvent) -> Unit, onMake: () -> Unit) {
    SheetRow(
        title = workspace.branch?.let { "$it, in the project folder" } ?: "The project folder",
        subtitle = "Changes show up right away on ${computerName ?: "the computer"}",
        icon = TroupeIcons.GitBranch,
        selected = workspace.mode == WorkspaceMode.Current,
        onClick = { onEvent(LauncherEvent.UseProjectFolder) },
    )
    val reason = workspace.disabledReasons[WorkspaceMode.New]
    SheetRow(
        title = workspace.baseBranch?.let { "New worktree from $it" } ?: WorkspaceMode.New.label,
        subtitle = if (workspace.typedBranch.isNullOrBlank()) "A separate copy. Safe next to other agents" else "A separate copy on ${workspace.newBranch}",
        icon = TroupeIcons.GitMerge,
        selected = workspace.mode == WorkspaceMode.New,
        enabled = reason == null,
        reason = reason,
        end = if (reason != null) {
            null
        } else {
            { TroupeIconButton(TroupeIcons.Edit, "Name and base of the new worktree", onClick = onMake, tint = TroupeTheme.colors.mutedForeground) }
        },
        onClick = { onEvent(LauncherEvent.UseNewWorktree) },
    )
    if (workspace.worktrees.isEmpty()) return
    SectionLabel("Existing worktrees", top = 14.dp)
    val picked = workspace.worktree?.path?.takeIf { workspace.mode == WorkspaceMode.Existing }
    Findable(remember(workspace.worktrees, picked) { workspace.worktrees.sortedByDescending { it.path == picked } }, "Find a worktree", { "${it.name} ${it.branch} ${it.usedBy.orEmpty()}" }) { worktree ->
        key(worktree.path) {
            SheetRow(
                title = worktree.name,
                subtitle = worktree.usedBy?.let { "Used by $it" } ?: worktree.branch,
                icon = TroupeIcons.FolderGit2,
                selected = worktree.path == picked,
                enabled = worktree.disabledReason == null,
                reason = worktree.disabledReason,
                onClick = { onEvent(LauncherEvent.UseWorktree(worktree.path)) },
            )
        }
    }
}

/** The new worktree's own page: what its branch is called and where it starts. */
@Composable
private fun NewWorktree(workspace: LauncherWorkspace, onEvent: (LauncherEvent) -> Unit) {
    // The field has its own text: the words come back from the model a moment later.
    var name by rememberSaveable { mutableStateOf(workspace.typedBranch.orEmpty()) }
    SectionLabel("Branch name", top = 4.dp)
    Box(Modifier.padding(horizontal = TroupeLayout.SheetInset, vertical = 3.dp).testTag("worktree-name")) {
        // The field covers its hint, which a screen reader therefore does not find.
        val description = if (name.isEmpty()) "Branch name, ${workspace.proposedBranch} when left empty" else "Branch name"
        DecisionField(name, description, hint = workspace.proposedBranch) {
            name = it
            onEvent(LauncherEvent.NameNewWorktree(it))
        }
    }
    if (name.isNotBlank() && workspace.newBranch != name.trim()) RowNote("The branch will be ${workspace.newBranch}")
    SectionLabel("Start from", top = 14.dp)
    Findable(workspace.bases, "Find a branch", { it }) { base ->
        key(base) {
            SheetRow(
                title = base,
                icon = TroupeIcons.GitBranch,
                selected = base == workspace.baseBranch,
                onClick = { onEvent(LauncherEvent.PickBase(base)) },
            )
        }
    }
}

/** The rows of [all]. More than [FEW] get a field to find one, and only the first [MOST] of what it finds are drawn. */
@Composable
private fun <T> Findable(all: List<T>, label: String, words: (T) -> String, row: @Composable (T) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    if (all.size > FEW) {
        SheetSearchField(query, { query = it }, placeholder = label, label = label, modifier = Modifier.padding(horizontal = TroupeLayout.SheetInset, vertical = 4.dp))
    }
    val found = remember(all, query) { if (query.isBlank()) all else all.filter { words(it).contains(query.trim(), ignoreCase = true) } }
    found.take(MOST).forEach { row(it) }
    when {
        found.isEmpty() -> RowNote("Nothing with that name")
        found.size > MOST -> RowNote("${found.size - MOST} more. Type to find one.")
    }
}

private const val FEW = 8
private const val MOST = 40
