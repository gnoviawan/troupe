package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.skills.SkillsEvent
import dev.usetroupe.android.feature.settings.skills.SkillsList
import dev.usetroupe.android.feature.settings.skills.SkillsUiState
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update

/** The skills of the computer and of its open project, read again each time the page opens. */
@OptIn(ExperimentalCoroutinesApi::class)
class SkillsViewModel(workspace: StateFlow<HostWorkspace?>, computer: Flow<SettingsComputer?>) : ViewModel() {
    private val filter = MutableStateFlow("")
    private val tries = MutableStateFlow(0)
    private var last: Pair<List<String?>, SkillsList.Ready>? = null

    /** The list with the computer it is of. */
    private val list: Flow<Pair<String?, SkillsList>> = workspace.flatMapLatest { ws ->
        if (ws == null) return@flatMapLatest flowOf<Pair<String?, SkillsList>>(null to SkillsList.Loading)
        val project = ws.projects.map { it.loaded to it.activeProject }.distinctUntilChanged()
        combine(project, tries) { shown, _ -> shown }.flatMapLatest { (loaded, shown) ->
            val key = listOf(ws.hostId, shown?.id?.value, shown?.path)
            flow<SkillsList> {
                emit(last?.takeIf { it.first == key }?.second ?: SkillsList.Loading)
                if (!loaded) return@flow
                val read = SettingsMapping.skills(ws.files.skills(shown?.path), shown?.name)
                if (read is SkillsList.Ready) last = key to read
                emit(read)
            }
        }.map { ws.hostId to it }
    }

    val state: StateFlow<SkillsUiState> = combine(computer, filter, list) { shown, words, (hostId, skills) ->
        SkillsUiState(shown, words, if (shown?.id == hostId) skills else SkillsList.Loading)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), SkillsUiState())

    fun onEvent(event: SkillsEvent) {
        when (event) {
            is SkillsEvent.Filter -> filter.value = event.words
            SkillsEvent.Retry -> tries.update { it + 1 }
        }
    }
}
