package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.projects.ProjectRename
import dev.usetroupe.android.feature.settings.projects.ProjectsCopy
import dev.usetroupe.android.feature.settings.projects.ProjectsEvent
import dev.usetroupe.android.feature.settings.projects.ProjectsUiState
import dev.usetroupe.android.feature.settings.projects.SettingsProject
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** The projects of the computer in use: their names, folders and which one is the default. */
@OptIn(ExperimentalCoroutinesApi::class)
class ProjectsViewModel(private val workspace: StateFlow<HostWorkspace?>, computer: Flow<SettingsComputer?>) : ViewModel() {
    private val local = MutableStateFlow(Local())

    private val projects: Flow<List<SettingsProject>?> =
        workspace.flatMapLatest { ws -> ws?.projects?.map(SettingsMapping::projects) ?: flowOf(null) }

    val state: StateFlow<ProjectsUiState> = combine(computer, projects, local) { shown, list, l ->
        ProjectsUiState(shown, list, l.rename, l.notSaved)
    }.stateIn(viewModelScope, SharingStarted.Eagerly, ProjectsUiState())

    init {
        // What was open and refused on one computer has nothing to say about the next.
        viewModelScope.launch { workspace.map { it?.hostId }.distinctUntilChanged().drop(1).collect { onOpened() } }
    }

    /** Another project's page: nothing of the last one stays on it, also not an answer that comes later. */
    fun onOpened() = local.update { Local(visit = it.visit + 1) }

    fun onEvent(event: ProjectsEvent) {
        when (event) {
            is ProjectsEvent.StartRename -> state.value.projects?.firstOrNull { it.id == event.projectId }?.let { project ->
                local.update { it.copy(editor = it.editor + 1, rename = ProjectRename(project.id, project.name), notSaved = null) }
            }
            is ProjectsEvent.NameChange -> editRename { it.copy(value = event.value, error = null) }
            ProjectsEvent.SaveRename -> saveRename()
            ProjectsEvent.CancelRename -> local.update { it.copy(rename = null) }
            is ProjectsEvent.MakeDefault -> makeDefault(event.projectId)
        }
    }

    private fun saveRename() {
        val (visit, editor, open) = local.value
        val rename = open ?: return
        if (rename.saving) return
        val name = rename.value.trim()
        if (name.isEmpty()) return editRename { it.copy(error = ProjectsCopy.NAME_EMPTY) }
        val ws = workspace.value ?: return
        editRename { it.copy(saving = true, error = null) }
        viewModelScope.launch {
            val result = ws.renameProject(ProjectId(rename.projectId), name)
            val refusal = (result as? RenameProjectResult.Failed)?.let { it.message ?: ProjectsCopy.NOT_SAVED }
            answer(visit) { l ->
                when {
                    l.editor == editor && l.rename != null -> l.copy(rename = refusal?.let { l.rename.copy(saving = false, error = it) })
                    // The sheet was closed before the answer: a refusal is said on the page.
                    refusal != null -> l.copy(notSaved = refusal)
                    else -> l
                }
            }
        }
    }

    private fun makeDefault(projectId: String) {
        val ws = workspace.value ?: return
        val visit = local.value.visit
        local.update { it.copy(notSaved = null) }
        viewModelScope.launch {
            val result = ws.setDefaultProject(ProjectId(projectId))
            answer(visit) { it.copy(notSaved = (result as? SetDefaultResult.Failed)?.let { no -> no.message ?: ProjectsCopy.NOT_SAVED }) }
        }
    }

    /** Shows an answer only on the page that asked. */
    private fun answer(visit: Int, change: (Local) -> Local) = local.update { if (it.visit == visit) change(it) else it }

    private fun editRename(change: (ProjectRename) -> ProjectRename) = local.update { it.copy(rename = it.rename?.let(change)) }

    /**
     * @param visit counts the pages opened, and [editor] the rename sheets on this one, so a late
     *   answer finds out whether the one that asked is still there
     */
    private data class Local(val visit: Int = 0, val editor: Int = 0, val rename: ProjectRename? = null, val notSaved: String? = null)
}
