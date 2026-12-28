package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.projects.files.Tick

sealed interface CommitResult {
    data object Done : CommitResult

    /** The folder, the index or the branch is no longer what the person ticked. Nothing was committed. */
    data object Moved : CommitResult

    /** [path] has a merge conflict; staging it would call the conflict solved. Nothing was committed. */
    data class Conflict(val path: String) : CommitResult

    /** Git took [path] without a change, as it does with a submodule that has only its own changes. Nothing was committed. */
    data class NotAdded(val path: String) : CommitResult

    /** The computer refused. [path] is the file it was at, null for the commit itself. */
    data class Failed(val failure: WorkspaceResult.Failed, val path: String? = null) : CommitResult
}

/**
 * Commits exactly the ticked files. `/git/commit` takes the whole index and has no list of files, so
 * this brings the index to the ticks, reads it back, and commits only if it holds the ticked files and
 * nothing else. It stops before it writes when what is staged changed since the person looked, and the
 * commit itself is refused when another one landed meanwhile. Stopped halfway, the folder is untouched
 * and every file is where it was, only staged or not.
 *
 * [project] is the folder every request runs in, [inFolder] a repository path relative to it.
 */
internal class TickedCommit(private val api: WorkspaceApi, private val project: String, private val inFolder: (String) -> String) {
    suspend fun run(shown: List<FileChange>, ticks: Map<String, Tick>, title: String, description: String): CommitResult = try {
        val ticked = shown.filter { ticks[it.path] != Tick.Out }
        val left = shown.filter { ticks[it.path] == Tick.Out }

        // The head first: a commit that lands at any later moment makes the host refuse ours.
        val head = api.log(project, 1, allBranches = false).orStop().firstOrNull()?.hash.orEmpty()
        val now = changes()
        if (!now.containsAll(ticked) || staged(now) != staged(shown)) throw Stop(CommitResult.Moved)
        ticked.filter { it.staged != null && it.unstaged != null }.forEach { refuseConflict(it.path) }

        stage(ticked.filter { it.unstaged != null && ticks[it.path] == Tick.In }, now)
        unstage(left.filter { it.staged != null }, shown)

        val ready = changes()
        val wanted = ticked.map { it.path }.toSet()
        val inIndex = staged(ready).map { it.path }
        if (!wanted.containsAll(inIndex)) throw Stop(CommitResult.Moved)
        ready.firstOrNull { it.path in wanted && it.staged == null }?.let { throw Stop(CommitResult.NotAdded(it.path)) }
        if (inIndex.isEmpty()) throw Stop(CommitResult.Moved)

        when (val result = api.commit(project, title, description, expectedHead = head)) {
            is WorkspaceResult.Ok -> CommitResult.Done
            is WorkspaceResult.Failed ->
                if (result.code == WorkspaceCodes.PRECONDITION_FAILED) CommitResult.Moved else CommitResult.Failed(result)
        }
    } catch (stop: Stop) {
        stop.result
    }

    private suspend fun stage(files: List<FileChange>, now: List<FileChange>) {
        val steps = CommitTicks.stageSteps(
            ticked = files.map { inFolder(it.path) }.toSet(),
            changed = now.filter { it.unstaged != null }.map { inFolder(it.path) }.toSet(),
        )
        for (step in steps) api.stage(project, step).orStop(step)
    }

    /** A renamed file is one row, by its new name; out of the index its old name shows up staged as deleted. */
    private suspend fun unstage(files: List<FileChange>, shown: List<FileChange>) {
        for (file in files) api.unstage(project, inFolder(file.path)).orStop(file.path)
        if (files.none { it.staged == GitFileStatus.Renamed }) return
        val known = shown.map { it.path }.toSet()
        val oldNames = changes().filter { it.staged == GitFileStatus.Deleted && it.path !in known }
        for (old in oldNames) api.unstage(project, inFolder(old.path)).orStop(old.path)
    }

    /** `/git/status` says "modified" twice for a file with a conflict, so its diff has to tell. */
    private suspend fun refuseConflict(path: String) {
        val diff = api.diff(project, inFolder(path), staged = false).orStop(path)
        if (CONFLICT.any { diff.trimStart().startsWith(it) }) throw Stop(CommitResult.Conflict(path))
    }

    private suspend fun changes(): List<FileChange> = CommitTicks.changes(api.status(project).orStop())

    private fun staged(changes: List<FileChange>) = changes.filter { it.staged != null }

    private class Stop(val result: CommitResult) : Exception(null, null, false, false)

    private fun <T> WorkspaceResult<T>.orStop(path: String? = null): T = when (this) {
        is WorkspaceResult.Ok -> value
        is WorkspaceResult.Failed -> throw Stop(CommitResult.Failed(this, path))
    }

    private companion object {
        /** What git diff prints for an unmerged path, in all its forms. */
        val CONFLICT = listOf("diff --cc", "diff --combined", "* Unmerged path")
    }
}
