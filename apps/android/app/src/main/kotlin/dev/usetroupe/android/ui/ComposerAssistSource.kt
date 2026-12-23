package dev.usetroupe.android.ui

import android.util.Log
import dev.usetroupe.android.core.data.composer.fileMentions
import dev.usetroupe.android.core.data.composer.findMentionTrigger
import dev.usetroupe.android.core.data.composer.mentionDebounceMs
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest

/**
 * Where a composer's menus look: [searchRoot] is the folder the `@` menu searches (the chat's
 * cwd, else the project), [skillsRoot] the project whose skills the `/` menu lists
 * (`ChatInputBar.tsx`: mentions on `session.cwd`, skills on `projectRoot ?? session.cwd`).
 */
internal data class AssistTarget(val workspace: HostWorkspace?, val searchRoot: String?, val skillsRoot: String?)

/** The `/skills` answer for a target: the skills, or why the read failed (shown in the `/` menu). */
internal data class SkillsLoad(val skills: List<AgentSkill> = emptyList(), val error: String? = null)

/**
 * The host data behind a composer's menus, shared by the chat and New chat: the installed skills,
 * read once per target, and the file search for the draft's `@` query, debounced, with a newer
 * query cancelling the one in flight (`use-composer-mentions.ts`). A bare `@` searches nothing.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class ComposerAssistSource(scope: CoroutineScope, target: Flow<AssistTarget>, draft: Flow<ComposerDraft>) {
    val skills: StateFlow<SkillsLoad> = target
        .map { it.workspace to it.skillsRoot }
        .distinctUntilChanged()
        .mapLatest { (ws, root) ->
            when (val result = ws?.files?.skills(root)) {
                is WorkspaceResult.Ok -> SkillsLoad(result.value)
                is WorkspaceResult.Failed -> {
                    Log.w("TroupeConn", "composer skills read failed: root=$root ${result.message}")
                    SkillsLoad(error = result.message)
                }
                null -> SkillsLoad()
            }
        }
        .stateIn(scope, SharingStarted.WhileSubscribed(5_000), SkillsLoad())

    private val query: Flow<String?> = draft
        .map { d -> d.caret?.let { findMentionTrigger(d.triggerText, it) }?.query }
        .distinctUntilChanged()

    val files: StateFlow<FileSearch> = combine(target.map { it.workspace to it.searchRoot }.distinctUntilChanged(), query) { (ws, root), q ->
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
                is WorkspaceResult.Failed -> FileSearch.Failed(q, result.message)
            },
        )
    }.stateIn(scope, SharingStarted.WhileSubscribed(5_000), FileSearch.Idle)
}
