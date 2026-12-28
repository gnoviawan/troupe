package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.projects.files.Tick

sealed interface CommitResult {
    data object Done : CommitResult

    /** The folder, the index or the last commit is no longer what the person ticked. Nothing was committed. */
    data object Moved : CommitResult

    /** The computer is on [now], not on the branch the person saw; null for no branch. Nothing was committed. */
    data class OtherBranch(val now: String?) : CommitResult

    /** The computer did not say where the repository starts, so no path can be sent to it. Nothing was committed. */
    data object NoRoot : CommitResult

    /** [path] has a merge conflict; staging it would call the conflict solved. Nothing was committed. */
    data class Conflict(val path: String) : CommitResult

    /**
     * Git took [path] without a change, as it does with a submodule that has only its own changes. With
     * [partStaged] the index has a part of it, which can go in alone. Nothing was committed.
     */
    data class NotAdded(val path: String, val partStaged: Boolean = false) : CommitResult

    /** The computer refused. [path] is the file it was at, null for the commit itself. */
    data class Failed(val failure: WorkspaceResult.Failed, val path: String? = null) : CommitResult
}

/**
 * Commits exactly the ticked files. `/git/commit` takes the whole index and has no list of files, so
 * this brings the index to the ticks, reads it back, and commits only if it holds the ticked files and
 * nothing else. It stops before it writes when the branch or what is staged changed since the person
 * looked, and the commit itself is refused when another one landed meanwhile. Stopped halfway, the
 * folder is untouched and every file is where it was, only staged or not.
 *
 * [project] is the folder every request runs in, [prefix] where it lies in the repository ("" or
 * "web/"), [branch] the one the person saw.
 */
internal class TickedCommit(
    private val api: WorkspaceApi,
    private val project: String,
    private val prefix: String,
    private val branch: String?,
) {
    private fun inFolder(path: String) = path.removePrefix(prefix)

    suspend fun run(shown: List<FileChange>, ticks: Map<String, Tick>, title: String, description: String): CommitResult = try {
        val ticked = shown.filter { ticks[it.path] != Tick.Out }
        val left = shown.filter { ticks[it.path] == Tick.Out }

        // The head first: a commit that lands at any later moment makes the host refuse ours.
        val head = api.log(project, 1, allBranches = false).orStop().firstOrNull()?.hash.orEmpty()
        val now = changes()
        if (!now.containsAll(ticked) || staged(now) != staged(shown)) throw Stop(CommitResult.Moved)
        ticked.filter { it.staged != null && it.unstaged != null }.forEach { refuseConflict(it.path, whole = ticks[it.path] == Tick.In) }
        refuseOtherBranch()

        val steps = stage(ticked.filter { it.unstaged != null && ticks[it.path] == Tick.In }, now)
        for (file in left) if (file.staged != null) api.unstage(project, inFolder(file.path)).orStop(file.path)

        val ready = changes()
        val wanted = ticked.map { it.path }.toSet()
        val inIndex = staged(ready)
        val extra = inIndex.filter { it.path !in wanted }
        if (extra.isNotEmpty()) {
            takeBack(extra, steps)
            throw Stop(CommitResult.Moved)
        }
        ready.firstOrNull { it.path in wanted && it.staged == null }?.let { throw Stop(CommitResult.NotAdded(it.path)) }
        if (inIndex.isEmpty() || !isWhole(ticked, now, ready)) throw Stop(CommitResult.Moved)
        refuseOtherBranch()

        when (val result = api.commit(project, title, description, expectedHead = head)) {
            is WorkspaceResult.Ok -> CommitResult.Done
            is WorkspaceResult.Failed ->
                if (result.code == WorkspaceCodes.PRECONDITION_FAILED) CommitResult.Moved else CommitResult.Failed(result)
        }
    } catch (stop: Stop) {
        stop.result
    }

    /** Returns what it staged: files, and folders in one step. */
    private suspend fun stage(files: List<FileChange>, now: List<FileChange>): List<String> {
        val steps = CommitTicks.stageSteps(
            ticked = files.map { inFolder(it.path) }.toSet(),
            changed = now.filter { it.unstaged != null }.map { inFolder(it.path) }.toSet(),
        )
        for (step in steps) {
            val refused = api.stage(project, step) as? WorkspaceResult.Failed ?: continue
            // `git add` of a tracked file in an ignored folder stages it and still exits 1.
            val wanted = files.map { it.path }.filter { path -> inFolder(path).let { it == step || it.startsWith("$step/") } }.toSet()
            if (refused.code == WorkspaceCodes.UNREACHABLE || changes().any { it.path in wanted && it.unstaged != null }) {
                throw Stop(CommitResult.Failed(refused, step))
            }
        }
        return steps
    }

    /**
     * A file that appeared in a folder while the folder was staged came along with it. Off the index
     * again, or it would show with a tick that nobody made. Two kinds stay: a file that is not the same
     * in the folder, for then somebody may have staged a part of it and only the index has that, and a
     * deletion, which can be the old name of a rename that was staged on the computer.
     */
    private suspend fun takeBack(extra: List<FileChange>, steps: List<String>) {
        extra.filter { it.staged != GitFileStatus.Deleted && it.unstaged == null && it.path.startsWith(prefix) }.map { inFolder(it.path) }
            .filter { path -> steps.any { path.startsWith("$it/") } }
            .forEach { api.unstage(project, it) }
    }

    /**
     * The index holds every ticked file, and no deletion besides. The host lists a deletion and a new file
     * like it as one rename, under the new name. So each rename that is new since [now] has to stand for one
     * ticked deletion that is no longer listed: with a rename too many a deletion nobody ticked would go in,
     * with one too few a ticked file has its old text back.
     */
    private fun isWhole(ticked: List<FileChange>, now: List<FileChange>, ready: List<FileChange>): Boolean {
        val listed = ready.map { it.path }.toSet()
        val (deleted, others) = ticked.filter { it.path !in listed }.partition { (it.unstaged ?: it.staged) == GitFileStatus.Deleted }
        return others.isEmpty() && deleted.size == renames(ready) - renames(now)
    }

    private fun renames(changes: List<FileChange>) = changes.count { it.staged == GitFileStatus.Renamed }

    /** The host commits on whatever branch the folder is on. A new branch has the same head, so the head does not tell. */
    private suspend fun refuseOtherBranch() {
        val now = api.commitContext(project).orStop().branch
        if (now != branch) throw Stop(CommitResult.OtherBranch(now))
    }

    /**
     * `/git/status` says "modified" twice for a file with a conflict, so its diff has to tell. The host has
     * no diff for a submodule, which can have a conflict too, so the [whole] of one is never staged from here.
     */
    private suspend fun refuseConflict(path: String, whole: Boolean) {
        val diff = api.diff(project, inFolder(path), staged = false).orStop(path)
        if (CONFLICT.any { diff.trimStart().startsWith(it) }) throw Stop(CommitResult.Conflict(path))
        if (whole && diff.isBlank()) throw Stop(CommitResult.NotAdded(path, partStaged = true))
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
