package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.feature.settings.accounts.ProjectAccountsEvent
import dev.usetroupe.android.feature.settings.accounts.ProjectAccountsUiState
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Which login the chats of one project start on, for each agent with several. */
@OptIn(ExperimentalCoroutinesApi::class)
class ProjectAccountsViewModel(
    private val workspace: StateFlow<HostWorkspace?>,
    private val clock: () -> Long = ::epochMillis,
) : ViewModel() {
    /** @param visit counts the pages opened, so a late answer finds out whether its page is still there */
    private data class Local(val visit: Int = 0, val project: ProjectId? = null, val open: AccountProvider? = null, val notice: String? = null)

    private val local = MutableStateFlow(Local())

    val state: StateFlow<ProjectAccountsUiState> = combine(
        workspace.flatMapLatest { ws -> if (ws == null) flowOf(emptyMap()) else AccountsMapping.accountStates(ws) },
        local,
        everyMinute(clock),
    ) { states, l, now ->
        val project = l.project ?: return@combine ProjectAccountsUiState()
        val rows = states.values.filterIsInstance<AccountsState.Loaded>().mapNotNull { AccountsMapping.projectAccount(it.value, project, now) }
        ProjectAccountsUiState(rows, rows.firstOrNull { it.provider == l.open }, l.notice)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ProjectAccountsUiState())

    /** @param again the page was there before, as when the phone is turned: its open sheet and its refusal stay */
    fun show(project: String, again: Boolean = false) =
        local.update { if (again && it.project?.value == project) it else Local(it.visit + 1, ProjectId(project)) }

    fun onEvent(event: ProjectAccountsEvent) {
        when (event) {
            is ProjectAccountsEvent.Open -> local.update { it.copy(open = event.provider, notice = null) }
            ProjectAccountsEvent.Close -> local.update { it.copy(open = null) }
            is ProjectAccountsEvent.Pick -> pick(event)
        }
    }

    private fun pick(event: ProjectAccountsEvent.Pick) {
        val accounts = workspace.value?.accounts ?: return
        val (visit, project) = local.value
        if (project == null) return
        local.update { it.copy(open = null, notice = null) }
        viewModelScope.launch {
            val notice = AccountsMapping.refusal(accounts.setProjectAccount(event.provider, project, event.accountId?.let(::AccountId)))
            local.update { if (it.visit == visit) it.copy(notice = notice) else it }
        }
    }
}
