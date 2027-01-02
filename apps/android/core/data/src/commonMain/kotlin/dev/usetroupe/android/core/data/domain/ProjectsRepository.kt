package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.ProjectList
import dev.usetroupe.android.core.model.ProjectSummary
import dev.usetroupe.android.core.model.SetDefaultProjectPayload
import dev.usetroupe.android.core.model.UpdateProjectPayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.launch

/** A project as the sidebar and the new-chat launcher show it (`project_registry/mod.rs` `ProjectSummary`). */
data class Project(
    val id: ProjectId,
    val name: String,
    /** A desktop `ProjectColor` token; a phone theme maps it to its own tints. */
    val color: String,
    /** Null: the project cannot start chats, and a pathless project cannot become the host default. */
    val path: String? = null,
    val archived: Boolean = false,
    val isDefault: Boolean = false,
) {
    val canStartChats: Boolean get() = path != null && !archived
}

/** The result of [ProjectsRepository.setDefault]. */
sealed interface SetDefaultResult {
    /** The host changed its default; the `projects` watch brings the new flag to every device. */
    data object Set : SetDefaultResult

    /** `not_found` for an unknown, archived or pathless project, or no answer. */
    data class Failed(val code: String?, val message: String?) : SetDefaultResult
}

/** The project list plus this device's pick. */
data class ProjectsState(
    val projects: List<Project> = emptyList(),
    /** The host default, not this device's pick. */
    val defaultProjectId: ProjectId? = null,
    /**
     * This device's active project (device-scoped store key `device/<id>/active-project` on the
     * desktop). Switching it changes the chat list only: the connection, its watches and every
     * live PTY/session stay exactly as they are.
     */
    val activeProjectId: ProjectId? = null,
    /** The projects are known, from the host or from what this phone kept. */
    val loaded: Boolean = false,
    /** The host itself said which projects there are. A project that is missing before that can be a new one. */
    val live: Boolean = false,
) {
    val activeProject: Project? get() = projects.firstOrNull { it.id == activeProjectId }
    val selectable: List<Project> get() = projects.filter { !it.archived }
}

/** What `update_project` answered. */
sealed interface RenameProjectResult {
    data object Renamed : RenameProjectResult

    data class Failed(val message: String?) : RenameProjectResult
}

/**
 * The project list, from the `projects` watch and nothing else (protocol.md §3.2: every delta is
 * the full list). Selecting a project is device-local: it never sends a frame and never restarts
 * a watch, so switching projects cannot disturb a running turn on another project. Only
 * [setDefault] changes the host, for every device.
 */
class ProjectsRepository(
    private val link: HostLink,
    scope: CoroutineScope,
) {
    private val _state = MutableStateFlow(ProjectsState())
    val state: StateFlow<ProjectsState> = _state.asStateFlow()

    private val _list = MutableStateFlow<ProjectList?>(null)

    /** The list as the host gave it; null before it did. */
    internal val list: StateFlow<ProjectList?> = _list.asStateFlow()

    /** Shows what this phone kept of the list, unless the host was faster. */
    internal fun seed(kept: ProjectList) {
        if (!_state.value.loaded) onList(kept, live = false)
    }

    init {
        scope.launch {
            link.watch(WsWatchName.Projects)
                .catch { failure ->
                    DataLog.warn("projects watch ended: ${simpleNameOf(failure)}")
                }
                .collect { update ->
                    when (update) {
                        is WatchUpdate.Projects -> {
                            _list.value = update.list
                            onList(update.list, live = true)
                        }
                        is WatchUpdate.Malformed -> DataLog.warn("projects watch frame did not decode: ${update.reason}")
                        else -> Unit
                    }
                }
        }
    }

    /** The project with [id], or null when the host no longer lists it. */
    fun project(id: ProjectId): Project? = _state.value.projects.firstOrNull { it.id == id }

    /**
     * Picks the project this device shows. A pick the host no longer lists (archived or removed)
     * falls back to the host default, so the drawer can never point at a dead project.
     */
    fun select(projectId: ProjectId?) {
        val current = _state.value
        val next = projectId?.takeIf { id -> current.projects.any { it.id == id && !it.archived } }
        _state.value = current.copy(activeProjectId = next ?: fallbackActive(current))
    }

    /**
     * `set_default_project`: the project a device with no pick of its own starts in
     * (`src-tauri/src/web/ws/projects.rs` `handle_set_default_project`). Nothing changes here
     * until the `projects` watch delivers the new list, as in `ProjectSwitcherDrawer.tsx`.
     */
    suspend fun setDefault(projectId: ProjectId): SetDefaultResult {
        val reply = link.request(WsMethods.SetDefaultProject, SetDefaultProjectPayload(projectId))
        if (reply.okOrNull() != null) return SetDefaultResult.Set
        DataLog.warn("set_default_project failed: ${reply.failureLabel()}")
        return SetDefaultResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
    }

    /**
     * `update_project` with a new name (`projects.rs` `handle_update_project`). As with
     * [setDefault], the list changes only when the `projects` watch brings it.
     */
    suspend fun rename(projectId: ProjectId, name: String): RenameProjectResult {
        val reply = link.request(WsMethods.UpdateProject, UpdateProjectPayload(projectId, name = name))
        if (reply.okOrNull() != null) return RenameProjectResult.Renamed
        DataLog.warn("update_project failed: ${reply.failureLabel()}")
        return RenameProjectResult.Failed(reply.failureText())
    }

    private fun onList(list: ProjectList, live: Boolean) {
        val projects = list.projects.map {
            Project(
                id = it.id,
                name = it.name,
                color = it.color,
                path = it.path,
                archived = it.isArchived,
                isDefault = it.isDefault,
            )
        }
        val hostDefault = list.defaultProjectId ?: projects.firstOrNull { it.isDefault }?.id
        val next = _state.value.copy(projects = projects, defaultProjectId = hostDefault, loaded = true, live = live)
        val stillValid = next.activeProjectId?.let { id -> projects.any { it.id == id && !it.archived } } == true
        _state.value = next.copy(activeProjectId = if (stillValid) next.activeProjectId else fallbackActive(next))
    }

    /** The host default when it is usable, else the first unarchived project that can start chats. */
    private fun fallbackActive(state: ProjectsState): ProjectId? =
        state.defaultProjectId?.takeIf { id -> state.projects.any { it.id == id && !it.archived } }
            ?: state.projects.firstOrNull { it.canStartChats }?.id
            ?: state.projects.firstOrNull { !it.archived }?.id
}

/** A project summary as the domain sees it, for callers that only have the wire type. */
internal fun ProjectSummary.toProject(): Project = Project(
    id = id,
    name = name,
    color = color,
    path = path,
    archived = isArchived,
    isDefault = isDefault,
)
