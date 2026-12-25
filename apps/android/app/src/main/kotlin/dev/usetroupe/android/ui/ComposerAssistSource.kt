package dev.usetroupe.android.ui

import android.util.Log
import dev.usetroupe.android.core.data.composer.fileMentions
import dev.usetroupe.android.core.data.composer.findMentionTrigger
import dev.usetroupe.android.core.data.composer.mentionDebounceMs
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.AssistFailure
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.flow.update

/**
 * Where a composer's menus look: [searchRoot] is the folder the `@` menu searches (the chat's
 * cwd, else the project), [skillsRoot] the project whose skills the `/` menu lists
 * (`ChatInputBar.tsx`: mentions on `session.cwd`, skills on `projectRoot ?? session.cwd`).
 */
internal data class AssistTarget(val workspace: HostWorkspace?, val searchRoot: String?, val skillsRoot: String?)

/** The `/skills` answer for a target: the skills, or the kind of failure the `/` menu shows. */
internal data class SkillsLoad(val skills: List<AgentSkill> = emptyList(), val failure: AssistFailure? = null)

/** The host's own words stay in the log: the menu gets only what the user can act on. */
private fun WorkspaceResult.Failed.assistFailure(read: String): AssistFailure {
    Log.w("TroupeConn", "composer $read read failed: $code $message")
    return if (code == WorkspaceCodes.ROUTE_REFUSED) AssistFailure.HostTooOld else AssistFailure.Failed
}

/**
 * The host data behind a composer's menus, shared by the chat and New chat: the installed skills,
 * read once per target, and the file search for the draft's `@` query, debounced, with a newer
 * query cancelling the one in flight (`use-composer-mentions.ts`). A bare `@` searches nothing.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class ComposerAssistSource(scope: CoroutineScope, target: Flow<AssistTarget>, draft: Flow<ComposerDraft>) {
    /** Bumped by Retry, so the same read runs again. */
    private val skillsRetries = MutableStateFlow(0)
    private val searchRetries = MutableStateFlow(0)

    fun onEvent(event: AssistEvent) {
        when (event) {
            AssistEvent.RetrySkills -> skillsRetries.update { it + 1 }
            AssistEvent.RetrySearch -> searchRetries.update { it + 1 }
            else -> Unit
        }
    }

    /** The read [skills] holds the answer to. */
    private var skillsRead: Any? = null

    val skills: StateFlow<SkillsLoad> = combine(target.map { it.workspace to it.skillsRoot }.distinctUntilChanged(), skillsRetries) { (ws, root), retries ->
        Triple(ws, root, retries)
    }.transformLatest { read ->
        val (ws, root) = read
        // Another target's skills carry its paths, and a failure line that stays hides the Retry tap.
        // A screen that comes back to the same target keeps its list while it reads again.
        if (read != skillsRead) emit(SkillsLoad())
        skillsRead = read
        emit(
            when (val result = ws?.files?.skills(root)) {
                is WorkspaceResult.Ok -> SkillsLoad(result.value)
                is WorkspaceResult.Failed -> SkillsLoad(failure = result.assistFailure("skills"))
                null -> SkillsLoad()
            },
        )
    }
        .stateIn(scope, SharingStarted.WhileSubscribed(5_000), SkillsLoad())

    private val query: Flow<String?> = draft
        .map { d -> d.caret?.let { findMentionTrigger(d.triggerText, it) }?.query }
        .distinctUntilChanged()

    val files: StateFlow<FileSearch> = combine(target.map { it.workspace to it.searchRoot }.distinctUntilChanged(), query, searchRetries) { (ws, root), q, _ ->
        Triple(ws, root, q)
    }.transformLatest { (ws, root, q) ->
        if (ws == null || root == null || q.isNullOrEmpty()) {
            emit(FileSearch.Idle)
            return@transformLatest
        }
        emit(FileSearch.Loading(q))
        delay(mentionDebounceMs(q))
        emit(
            when (val result = ws.files.findFiles(root, q)) {
                is WorkspaceResult.Ok -> FileSearch.Done(q, fileMentions(root, result.value.hits))
                is WorkspaceResult.Failed -> FileSearch.Failed(q, result.assistFailure("file search"))
            },
        )
    }.stateIn(scope, SharingStarted.WhileSubscribed(5_000), FileSearch.Idle)
}
