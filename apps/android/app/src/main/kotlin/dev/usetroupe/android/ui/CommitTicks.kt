package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.GitStatusEntry
import dev.usetroupe.android.feature.projects.files.Tick

/** One changed file of `/git/status`: what is [staged] of it, and what only the folder has. */
data class FileChange(val path: String, val staged: GitFileStatus?, val unstaged: GitFileStatus?) {
    /** Git reports a repository inside this one as a folder; it cannot be part of this one's commits. */
    val isRepository: Boolean get() = path.endsWith('/')
}

/** A person's tick, for the [change] it was made on. It no longer counts once the file changed state. */
data class ChosenTick(val change: FileChange, val tick: Tick)

/**
 * Which files go into the commit. With nothing staged on the computer every file does. Once something
 * is staged, that choice stands: only what is staged does. The ticks live on the phone until Commit.
 */
object CommitTicks {
    fun changes(entries: List<GitStatusEntry>): List<FileChange> = entries.groupBy { it.path }.toSortedMap().map { (path, of) ->
        FileChange(path, of.firstOrNull { it.staged }?.status, of.firstOrNull { !it.staged }?.status)
    }

    /**
     * What a tap on [change] goes through. A file that is staged in part is never left out: taking it
     * out of the index would lose the person's selection. And where the index has the only copy (the
     * file is gone from the folder), staging the rest would lose that copy, so there is no choice.
     * [inFolder] is false for a file outside the project's folder, which the host does not stage from here.
     */
    fun choices(change: FileChange, inFolder: Boolean = true): List<Tick> {
        val partly = change.staged != null && change.unstaged != null
        return when {
            change.isRepository -> listOf(Tick.Out)
            partly && inFolder && change.unstaged == GitFileStatus.Modified && change.staged != GitFileStatus.Deleted -> listOf(Tick.Part, Tick.In)
            partly -> listOf(Tick.Part)
            inFolder -> listOf(Tick.In, Tick.Out)
            else -> listOf(if (change.staged != null) Tick.In else Tick.Out)
        }
    }

    fun ticks(changes: List<FileChange>, chosen: Map<String, ChosenTick>, inFolder: (FileChange) -> Boolean = { true }): Map<String, Tick> {
        val anyStaged = changes.any { it.staged != null }
        return changes.associate { change ->
            val choices = choices(change, inFolder(change))
            val picked = chosen[change.path]?.takeIf { it.change == change }?.tick?.takeIf { it in choices }
            change.path to (picked ?: start(change, anyStaged, choices))
        }
    }

    private fun start(change: FileChange, anyStaged: Boolean, choices: List<Tick>): Tick = when {
        choices.size == 1 -> choices.single()
        change.staged != null -> choices.first()
        else -> if (anyStaged) Tick.Out else Tick.In
    }

    /**
     * What to stage for [ticked], as few steps as possible: a folder in one step when everything that
     * changed in it goes in. Never the whole project, so a file that appears meanwhile stays out.
     */
    fun stageSteps(ticked: Set<String>, changed: Set<String>): List<String> {
        val closed = (changed - ticked).flatMap(::folders).toSet()
        return ticked.sorted().map { path ->
            folders(path).firstOrNull { folder -> folder !in closed && ticked.count { it.startsWith("$folder/") } > 1 } ?: path
        }.distinct()
    }

    /** "src/ui/a.ts" lies in "src" and "src/ui", the outermost first. */
    private fun folders(path: String): List<String> =
        path.trimEnd('/').indices.filter { path[it] == '/' }.map { path.substring(0, it) }
}
