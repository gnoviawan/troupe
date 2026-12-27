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
        ProjectsUiState(shown, list, l.rename, l.defaultError)
    }.stateIn(viewModelScope, SharingStarted.Eagerly, ProjectsUiState())

    /** Another project's page: nothing of the last one stays on it. */
    fun onOpened() = local.update { Local() }

    fun onEvent(event: ProjectsEvent) {
        when (event) {
            is ProjectsEvent.StartRename -> state.value.projects?.firstOrNull { it.id == event.projectId }?.let { project ->
                local.update { it.copy(rename = ProjectRename(project.id, project.name)) }
            }
            is ProjectsEvent.NameChange -> editRename { it.copy(value = event.value, error = null) }
            ProjectsEvent.SaveRename -> saveRename()
            ProjectsEvent.CancelRename -> local.update { it.copy(rename = null) }
            is ProjectsEvent.MakeDefault -> makeDefault(event.projectId)
        }
    }

    private fun saveRename() {
        val rename = local.value.rename ?: return
        if (rename.saving) return
        val name = rename.value.trim()
        if (name.isEmpty()) return editRename { it.copy(error = ProjectsCopy.NAME_EMPTY) }
        val ws = workspace.value ?: return
        editRename { it.copy(saving = true, error = null) }
        viewModelScope.launch {
            when (val result = ws.renameProject(ProjectId(rename.projectId), name)) {
                RenameProjectResult.Renamed -> local.update { it.copy(rename = null) }
                is RenameProjectResult.Failed -> editRename { it.copy(saving = false, error = result.message ?: ProjectsCopy.NOT_SAVED) }
            }
        }
    }

    private fun makeDefault(projectId: String) {
        val ws = workspace.value ?: return
        local.update { it.copy(defaultError = null) }
        viewModelScope.launch {
            val result = ws.setDefaultProject(ProjectId(projectId))
            if (result is SetDefaultResult.Failed) local.update { it.copy(defaultError = result.message ?: ProjectsCopy.NOT_SAVED) }
        }
    }

    private fun editRename(change: (ProjectRename) -> ProjectRename) = local.update { it.copy(rename = it.rename?.let(change)) }

    private data class Local(val rename: ProjectRename? = null, val defaultError: String? = null)
}
