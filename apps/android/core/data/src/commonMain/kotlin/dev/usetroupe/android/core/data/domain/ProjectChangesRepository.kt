package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

/**
 * The uncommitted changes of a project's or a worktree's folder (`POST /git/diff-stat`). A folder
 * is read while someone collects it, and again when a turn ends in it or the computer comes back.
 */
class ProjectChangesRepository(
    private val chats: ChatsRepository,
    private val scope: CoroutineScope,
    private val load: suspend (folder: String) -> WorkspaceResult<GitDiffStat>,
) {
    /** A list of many projects asks for all of them; the computer runs git for a few at a time. */
    private val atOnce = Semaphore(4)
    private val folders = ConcurrentMap<String, StateFlow<GitDiffStat?>>()

    /**
     * [folder]'s changes: a project's path, or a chat's [ChatSummary.worktreePath]. Null before the
     * first answer and for a folder without git. Two chats of one folder share one answer.
     */
    fun of(folder: String): StateFlow<GitDiffStat?> = folders.computeIfAbsent(folder) {
        flow {
            chats.turnEndsIn(folder).conflate().collect {
                when (val answer = atOnce.withPermit { load(folder) }) {
                    is WorkspaceResult.Ok -> emit(answer.value)
                    is WorkspaceResult.Failed -> if (answer.code != WorkspaceCodes.UNREACHABLE) emit(null)
                }
            }
        }.stateIn(scope, SharingStarted.WhileSubscribed(STOP_AFTER_MS), null)
    }

    private companion object {
        const val STOP_AFTER_MS = 5_000L
    }
}
