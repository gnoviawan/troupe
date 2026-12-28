package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow

/** Where the chat runs (`c-branch`): the project's folder, a new worktree, then the worktrees that exist. */
@Composable
internal fun WorkspaceRows(workspace: LauncherWorkspace, computerName: String?, onEvent: (LauncherEvent) -> Unit) {
    SheetGroup(label = "Work on") {
        SheetRow(
            title = workspace.branch?.let { "$it, in the project folder" } ?: "The project folder",
            subtitle = "Changes show up right away on ${computerName ?: "the computer"}",
            icon = TroupeIcons.Folder,
            selected = workspace.mode == WorkspaceMode.Current,
            onClick = { onEvent(LauncherEvent.UseProjectFolder) },
        )
        val reason = workspace.disabledReasons[WorkspaceMode.New]
        SheetRow(
            title = workspace.baseBranch?.let { "New worktree from $it" } ?: WorkspaceMode.New.label,
            subtitle = reason ?: "A separate copy. Safe next to other agents",
            icon = TroupeIcons.FolderPlus,
            selected = workspace.mode == WorkspaceMode.New,
            enabled = reason == null,
            onClick = { onEvent(LauncherEvent.UseNewWorktree) },
        )
    }
    if (workspace.worktrees.isNotEmpty()) {
        SheetGroup(label = "Existing worktrees") {
            workspace.worktrees.forEach { worktree ->
                SheetRow(
                    title = worktree.name,
                    subtitle = worktree.disabledReason ?: worktree.usedBy?.let { "Used by $it" } ?: worktree.branch,
                    icon = TroupeIcons.FolderGit2,
                    selected = workspace.mode == WorkspaceMode.Existing && workspace.worktree?.path == worktree.path,
                    enabled = worktree.disabledReason == null,
                    onClick = { onEvent(LauncherEvent.UseWorktree(worktree.path)) },
                )
            }
        }
    }
}
