package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest

/**
 * Which checkout the open chat's Changes list reads, and when to read it again. [refreshKey]
 * changes when a file-changing or shell call settles or the turn starts or ends
 * ([WorkMapping.gitRefreshKey]).
 */
internal data class GitTarget(val api: WorkspaceApi?, val cwd: String?, val refreshKey: String)

/**
 * The open chat's uncommitted files (`useGitChangedFiles`, `use-git-changed-files.ts:68-120`):
 * `/git/status` and `/git/diff-stat` for the chat's folder, read when the folder changes and again
 * [debounceMs] after the refresh key settles. A failed status before any success means no
 * repository; a later failure keeps the last list. A failed diff stat counts 0 lines against the
 * chat's folder.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class ChatGitSource(scope: CoroutineScope, target: Flow<GitTarget>, private val debounceMs: Long = REFRESH_DEBOUNCE_MS) {
    private val refreshes = MutableStateFlow(0)

    val changes: StateFlow<GitChanges> = run {
        var lastFolder: Pair<WorkspaceApi?, String?>? = null
        var last: GitChanges = GitChanges.Loading
        combine(target.distinctUntilChanged(), refreshes) { t, n -> t to n }
            .transformLatest { (t, _) ->
                val folder = t.api to t.cwd
                val api = t.api
                val cwd = t.cwd?.takeIf { it.isNotBlank() }
                if (api == null || cwd == null) {
                    lastFolder = folder
                    last = GitChanges.Unavailable
                    emit(last)
                    return@transformLatest
                }
                if (folder != lastFolder) {
                    lastFolder = folder
                    last = GitChanges.Loading
                    emit(last)
                } else {
                    delay(debounceMs)
                }
                last = read(api, cwd, last)
                emit(last)
            }
            .stateIn(scope, SharingStarted.WhileSubscribed(5_000), GitChanges.Loading)
    }

    /** Read again now, after this client's own git write (a discard). */
    fun refresh() {
        refreshes.value++
    }

    private suspend fun read(api: WorkspaceApi, cwd: String, previous: GitChanges): GitChanges = coroutineScope {
        val status = async { api.status(cwd) }
        val stat = async { api.diffStat(cwd) }
        when (val entries = status.await()) {
            is WorkspaceResult.Failed -> if (previous is GitChanges.Ready) previous else GitChanges.Unavailable
            is WorkspaceResult.Ok -> {
                val counts = (stat.await() as? WorkspaceResult.Ok)?.value
                GitChanges.Ready(
                    root = counts?.root?.ifEmpty { null } ?: cwd,
                    files = WorkMapping.gitChangedFiles(entries.value, counts),
                )
            }
        }
    }

    companion object {
        /** `GIT_CHANGES_REFRESH_DEBOUNCE_MS`. */
        const val REFRESH_DEBOUNCE_MS = 500L
    }
}
