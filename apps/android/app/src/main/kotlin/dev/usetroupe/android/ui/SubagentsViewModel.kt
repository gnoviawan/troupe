package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.SetupResult
import dev.usetroupe.android.core.model.SubagentSettings
import dev.usetroupe.android.core.model.SubagentSettingsChange
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.subagents.SubagentsCopy
import dev.usetroupe.android.feature.settings.subagents.SubagentsEvent
import dev.usetroupe.android.feature.settings.subagents.SubagentsPage
import dev.usetroupe.android.feature.settings.subagents.SubagentsUiState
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
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Whether agents of the computer in use may start subagents, how many and how deep. */
@OptIn(ExperimentalCoroutinesApi::class)
class SubagentsViewModel(private val workspace: StateFlow<HostWorkspace?>, private val computer: StateFlow<SettingsComputer?>) : ViewModel() {
    /**
     * @param wanted what the taps not answered yet ask for, shown at once
     * @param waiting how many those are
     */
    private data class Local(val wanted: SubagentSettingsChange = SubagentSettingsChange(), val waiting: Int = 0, val notSaved: String? = null)

    private val local = MutableStateFlow(Local())
    private val tries = MutableStateFlow(0)

    /** One change at a time, so the last tap is the last one the computer hears. */
    private val sending = Mutex()

    private val page: Flow<Pair<String?, SubagentsPage>> = combine(workspace, computer.isOnline(), tries) { ws, _, _ -> ws }.flatMapLatest { ws ->
        if (ws == null) return@flatMapLatest flowOf<Pair<String?, SubagentsPage>>(null to SubagentsPage.Loading)
        val repository = ws.subagentSettings ?: return@flatMapLatest flowOf(ws.hostId to SubagentsPage.TooOld)
        val read = flow<SetupResult<SubagentSettings>?> {
            emit(null)
            emit(repository.read())
        }
        combine(read, repository.settings, local) { answer, settings, l ->
            ws.hostId to when {
                answer == SetupResult.Unsupported -> SubagentsPage.TooOld
                settings != null -> SubagentsPage.Ready(AccountsMapping.subagents(settings.with(l.wanted)))
                answer == null -> SubagentsPage.Loading
                else -> SubagentsPage.Failed
            }
        }
    }

    val state: StateFlow<SubagentsUiState> = combine(computer, page, local) { shown, (hostId, page), l ->
        SubagentsUiState(shown, if (shown?.id == hostId) page else SubagentsPage.Loading, l.notSaved)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), SubagentsUiState())

    init {
        viewModelScope.launch { workspace.map { it?.hostId }.distinctUntilChanged().drop(1).collect { local.value = Local() } }
    }

    /** The page opened again: what was refused last time is old. */
    fun onOpened() = local.update { it.copy(notSaved = null) }

    fun onEvent(event: SubagentsEvent) {
        when (event) {
            is SubagentsEvent.SetOn -> change(SubagentSettingsChange(enabled = event.on))
            is SubagentsEvent.SetAtOnce -> change(SubagentSettingsChange(maxRunning = event.count.coerceIn(SubagentSettings.RUNNING)))
            is SubagentsEvent.SetLevels -> change(SubagentSettingsChange(maxDepth = event.count.coerceIn(SubagentSettings.DEPTH)))
            SubagentsEvent.Retry -> tries.update { it + 1 }
        }
    }

    private fun change(change: SubagentSettingsChange) {
        val ws = workspace.value ?: return
        val repository = ws.subagentSettings ?: return
        local.update { it.copy(wanted = it.wanted.over(change), waiting = it.waiting + 1, notSaved = null) }
        viewModelScope.launch {
            val result = sending.withLock { repository.change(change) }
            if (workspace.value !== ws) return@launch
            local.update {
                val waiting = it.waiting - 1
                Local(
                    // Until the last answer is in, the page keeps what was tapped.
                    wanted = if (waiting == 0) SubagentSettingsChange() else it.wanted,
                    waiting = waiting,
                    notSaved = refusal(result) ?: it.notSaved,
                )
            }
        }
    }

    private fun refusal(result: SetupResult<SubagentSettings>): String? = when (result) {
        is SetupResult.Done -> null
        SetupResult.MayNotApprove -> SettingsCopy.named(SubagentsCopy.MAY_NOT_APPROVE, computer.value?.name.orEmpty())
        SetupResult.ViewOnly -> SettingsCopy.WATCH_ONLY
        SetupResult.Unsupported -> SettingsCopy.named(SubagentsCopy.TOO_OLD, computer.value?.name.orEmpty())
        is SetupResult.Failed -> result.message ?: SubagentsCopy.NOT_SAVED
    }

    private fun SubagentSettings.with(wanted: SubagentSettingsChange) =
        copy(enabled = wanted.enabled ?: enabled, maxRunning = wanted.maxRunning ?: maxRunning, maxDepth = wanted.maxDepth ?: maxDepth)

    private fun SubagentSettingsChange.over(next: SubagentSettingsChange) =
        SubagentSettingsChange(next.enabled ?: enabled, next.maxRunning ?: maxRunning, next.maxDepth ?: maxDepth)
}
