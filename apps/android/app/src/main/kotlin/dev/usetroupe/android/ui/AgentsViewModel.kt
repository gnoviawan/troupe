package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.SetupResult
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.agents.AgentsCopy
import dev.usetroupe.android.feature.settings.agents.AgentsEvent
import dev.usetroupe.android.feature.settings.agents.AgentsList
import dev.usetroupe.android.feature.settings.agents.AgentsUiState
import dev.usetroupe.android.feature.settings.agents.SignInCopy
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

/** The agents of the computer in use, read again each time the page opens or the computer comes back. */
@OptIn(ExperimentalCoroutinesApi::class)
class AgentsViewModel(private val workspace: StateFlow<HostWorkspace?>, private val computer: StateFlow<SettingsComputer?>) : ViewModel() {
    private data class Local(val installs: Map<String, AccountsMapping.Install> = emptyMap(), val open: String? = null)

    private val local = MutableStateFlow(Local())
    private val tries = MutableStateFlow(0)
    private val signIn = SignInModel(viewModelScope) {}

    /** The list with the computer it is of. */
    private val list: Flow<Pair<String?, AgentsList>> = combine(workspace, computer.isOnline(), tries) { ws, _, _ -> ws }.flatMapLatest { ws ->
        if (ws == null) return@flatMapLatest flowOf<Pair<String?, AgentsList>>(null to AgentsList.Loading)
        val read = flow {
            emit(false)
            ws.refreshAgents()
            emit(true)
        }
        combine(ws.agentEntries, read, AccountsMapping.accountStates(ws), local) { entries, done, states, l ->
            ws.hostId to when {
                entries.isNotEmpty() -> AgentsList.Ready(AccountsMapping.agents(entries, states, l.installs))
                done -> AgentsList.Failed
                else -> AgentsList.Loading
            }
        }
    }

    val state: StateFlow<AgentsUiState> = combine(computer, list, local, signIn.state) { shown, (hostId, agents), l, signIn ->
        val list = if (shown?.id == hostId) agents else AgentsList.Loading
        AgentsUiState(shown, list, (list as? AgentsList.Ready)?.agents?.firstOrNull { it.id == l.open }, signIn)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), AgentsUiState())

    init {
        viewModelScope.launch {
            workspace.map { it?.hostId }.distinctUntilChanged().drop(1).collect {
                local.value = Local()
                signIn.close()
            }
        }
    }

    fun onEvent(event: AgentsEvent) {
        when (event) {
            is AgentsEvent.Open -> local.update { it.copy(open = event.id) }
            AgentsEvent.CloseSheet -> local.update { it.copy(open = null) }
            is AgentsEvent.Install -> install(event.id)
            is AgentsEvent.SignIn -> signIn(event.id)
            AgentsEvent.Retry -> tries.update { it + 1 }
            is AgentsEvent.InSignIn -> signIn.onEvent(event.event)
        }
    }

    private fun install(id: String) {
        val ws = workspace.value ?: return
        val setup = ws.agentSetup ?: return
        val entry = ws.agentEntries.value.firstOrNull { it.configId == id } ?: return
        if (local.value.installs[id]?.running == true) return
        local.update { it.copy(open = null, installs = it.installs + (id to AccountsMapping.Install(running = true))) }
        viewModelScope.launch {
            val refusal = when (val result = setup.install(entry.id)) {
                is SetupResult.Done -> null
                SetupResult.ViewOnly, SetupResult.MayNotApprove -> SignInCopy.VIEW_ONLY
                SetupResult.Unsupported -> SignInCopy.TOO_OLD.replace("{computer}", computer.value?.name.orEmpty())
                is SetupResult.Failed -> result.message ?: AgentsCopy.NOT_INSTALLED_NOW
            }
            if (workspace.value !== ws) return@launch
            local.update { it.copy(installs = if (refusal == null) it.installs - id else it.installs + (id to AccountsMapping.Install(false, refusal))) }
        }
    }

    private fun signIn(id: String) {
        val ws = workspace.value ?: return
        val entry = ws.agentEntries.value.firstOrNull { it.configId == id } ?: return
        val account = AccountProvider.forConfig(id)?.let { ws.accounts?.loaded(it)?.default }
        local.update { it.copy(open = null) }
        signIn.start(SignInTarget(ws, computer.value?.name.orEmpty(), id, entry.name, account?.id, account?.name?.takeUnless { account.builtin }))
    }
}

/** Turns true when the computer comes back, which is when a page reads again. */
internal fun Flow<SettingsComputer?>.isOnline(): Flow<Boolean> = map { it?.status == ComputerStatus.Online }.distinctUntilChanged()
