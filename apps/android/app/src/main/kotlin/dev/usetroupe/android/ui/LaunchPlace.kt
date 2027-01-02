package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.workspace.ProjectWorktrees
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.Worktree
import dev.usetroupe.android.core.data.workspace.WorktreeApi
import dev.usetroupe.android.feature.chat.composer.LauncherWorkspace
import dev.usetroupe.android.feature.chat.composer.LauncherWorktree
import dev.usetroupe.android.feature.chat.composer.WorkspaceMode

/** Where the next chat runs. A new launcher starts in the project's folder again: a worktree is never picked for the user. */
internal sealed interface LaunchPlace {
    data object Folder : LaunchPlace

    data class Existing(val worktree: Worktree) : LaunchPlace

    data object New : LaunchPlace
}

/** The user's answers for the next chat's place. */
internal data class PlacePick(
    val place: LaunchPlace = LaunchPlace.Folder,
    /** The base the user picked; null takes the project's default. */
    val base: String? = null,
    val typedBranch: String? = null,
    val proposedBranch: String = WorktreeApi.proposedBranch(),
    /** Kept when the computer did not answer, so Retry gets the worktree it may have made and not a second one. */
    val createId: String = WorktreeApi.newCommandId(),
    /** The user chose this since the last Send. */
    val picked: Boolean = false,
)

/** What the launcher shows of [pick] in a repository with [found]. */
internal fun workspaceOf(found: ProjectWorktrees, pick: PlacePick, chats: List<ChatSummary>, canChange: Boolean): LauncherWorkspace {
    val picked = (pick.place as? LaunchPlace.Existing)?.worktree
    // A worktree made for a chat that then failed is not in the list yet.
    val all = if (picked == null || found.worktrees.any { it.path == picked.path }) found.worktrees else found.worktrees + picked
    val base = pick.base?.takeIf { it in found.bases } ?: found.defaultBase ?: found.bases.firstOrNull()
    val newReason = when {
        !canChange -> ChatViewModel.VIEW_ONLY
        base == null -> LauncherWorkspace.NOTHING_TO_START_FROM
        else -> null
    }
    return LauncherWorkspace(
        mode = when (pick.place) {
            LaunchPlace.Folder -> WorkspaceMode.Current
            is LaunchPlace.Existing -> WorkspaceMode.Existing
            LaunchPlace.New -> WorkspaceMode.New
        },
        branch = found.currentBranch,
        baseBranch = base,
        bases = found.bases,
        proposedBranch = pick.proposedBranch,
        typedBranch = pick.typedBranch,
        worktree = picked?.shown(chats),
        worktrees = all.map { it.shown(chats) },
        disabledReasons = buildMap {
            if (all.isEmpty()) put(WorkspaceMode.Existing, LauncherWorkspace.NO_WORKTREES)
            newReason?.let { put(WorkspaceMode.New, it) }
        },
    )
}

private fun Worktree.shown(chats: List<ChatSummary>) = LauncherWorktree(
    path = path,
    name = name,
    branch = branch,
    usedBy = chats.filter { it.runsIn(path) }.maxByOrNull { it.updatedAt }?.displayTitle,
    disabledReason = LauncherWorkspace.OUTSIDE.takeIf { outside },
)

/** A chat started over the socket has only its folder on record: the host keeps `worktreePath` for desktop chats alone. */
private fun ChatSummary.runsIn(path: String) = folderKey(worktreePath ?: cwd) == folderKey(path)

private fun folderKey(path: String) = path.replace('\\', '/').trimEnd('/')

/** The branch the chat's header names while the chat starts; null has it read the project's folder. */
internal fun LaunchPlace.branchIn(shown: LauncherWorkspace?): String? = when (this) {
    LaunchPlace.Folder -> null
    is LaunchPlace.Existing -> worktree.branch
    LaunchPlace.New -> shown?.newBranch
}

/** Why the worktree was not made, as the desktop says it. */
internal fun WorkspaceResult.Failed.worktreeError(): String = "Worktree creation failed: $message"
