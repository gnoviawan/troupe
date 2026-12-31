package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.AccountResult
import dev.usetroupe.android.core.data.domain.AccountsRepository
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.SignInState
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.model.platform.randomUuid
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.accounts.AccountQuestion
import dev.usetroupe.android.feature.settings.accounts.AccountSheet
import dev.usetroupe.android.feature.settings.accounts.AccountsCopy
import dev.usetroupe.android.feature.settings.accounts.AccountsEvent
import dev.usetroupe.android.feature.settings.accounts.AccountsList
import dev.usetroupe.android.feature.settings.accounts.AccountsUiState
import dev.usetroupe.android.feature.settings.accounts.SettingsAccount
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

/** The accounts of the computer in use and how much of each is used. */
@OptIn(ExperimentalCoroutinesApi::class)
class AccountsViewModel(
    private val workspace: StateFlow<HostWorkspace?>,
    private val computer: StateFlow<SettingsComputer?>,
    private val clock: () -> Long = ::epochMillis,
) : ViewModel() {
    /** @param visit counts the pages opened, so an answer to an older one says nothing on this one */
    private data class Local(
        val visit: Int = 0,
        val sheet: AccountSheet? = null,
        val question: AccountQuestion? = null,
        val notice: String? = null,
        val checking: String? = null,
        val unanswered: Adding? = null,
    )

    /** An account that was sent and not answered: the same one goes out again under the same [command]. */
    private data class Adding(val provider: AccountProvider, val name: String, val command: CommandId) {
        override fun toString(): String = "Adding(provider=$provider)"
    }

    private data class Known(val hostId: String? = null, val list: AccountsList = AccountsList.Loading, val offered: List<AccountProvider> = emptyList())

    private val local = MutableStateFlow(Local())
    private val tries = MutableStateFlow(0)
    private val signIn = SignInModel(viewModelScope, ::signedIn)

    private val known: Flow<Known> = combine(workspace, computer.isOnline(), tries) { ws, _, _ -> ws }.flatMapLatest { ws ->
        if (ws == null) return@flatMapLatest flowOf(Known())
        combine(ws.agentEntries, AccountsMapping.accountStates(ws), everyMinute(clock)) { entries, states, now ->
            Known(
                ws.hostId,
                AccountsMapping.accounts(states, entries, now),
                AccountProvider.entries.filter { p -> states[p] is AccountsState.Loaded && entries.any { it.configId == p.configId && it.ready } },
            )
        }
    }

    val state: StateFlow<AccountsUiState> = combine(computer, known, local, signIn.state) { shown, known, l, signIn ->
        val here = shown?.id == known.hostId
        AccountsUiState(
            computer = shown,
            list = if (here) known.list else AccountsList.Loading,
            sheet = l.sheet,
            question = l.question,
            signIn = signIn,
            notice = l.notice,
            canAdd = here && known.offered.isNotEmpty(),
            checking = l.checking,
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), AccountsUiState())

    init {
        viewModelScope.launch {
            workspace.map { it?.hostId }.distinctUntilChanged().drop(1).collect {
                onOpened()
                signIn.close()
            }
        }
    }

    /** The page opens: what was open or refused last time is gone, also when its answer comes later. */
    fun onOpened() = local.update { Local(visit = it.visit + 1) }

    fun onEvent(event: AccountsEvent) {
        when (event) {
            is AccountsEvent.Use -> act { it.setDefault(event.provider, AccountId(event.accountId)) }
            is AccountsEvent.Open -> find(event.provider, event.accountId)?.let { account -> local.update { it.copy(sheet = AccountSheet.Open(event.provider, account)) } }
            is AccountsEvent.SignIn -> signIn(event.provider, event.accountId)
            is AccountsEvent.CheckUsage -> checkUsage(event.accountId)
            AccountsEvent.StartAdd -> startAdd()
            is AccountsEvent.PickProvider -> editAdd { it.copy(provider = event.provider, error = null) }
            is AccountsEvent.NameChange -> {
                editAdd { it.copy(name = event.name, error = null) }
                editRename { it.copy(name = event.name, error = null) }
            }
            AccountsEvent.SaveName -> saveName()
            AccountsEvent.StartRename -> (local.value.sheet as? AccountSheet.Open)?.let { open ->
                local.update { it.copy(sheet = AccountSheet.Rename(open.provider, open.account.id, open.account.name)) }
            }
            AccountsEvent.AskRemove -> askRemove()
            is AccountsEvent.SetSwitch ->
                if (event.on) local.update { it.copy(question = AccountQuestion.SwitchAtLimit(event.provider)) } else act { it.setAutoSwitch(event.provider, false) }
            AccountsEvent.Confirm -> confirm()
            AccountsEvent.CloseQuestion -> local.update { it.copy(question = null) }
            AccountsEvent.CloseSheet -> local.update { it.copy(sheet = null) }
            AccountsEvent.Retry -> tries.update { it + 1 }
            is AccountsEvent.InSignIn -> signIn.onEvent(event.event)
        }
    }

    private fun find(provider: AccountProvider, id: String): SettingsAccount? =
        (state.value.list as? AccountsList.Ready)?.providers?.firstOrNull { it.provider == provider }?.accounts?.firstOrNull { it.id == id }

    /** Runs a change and says on the page why it did not happen. */
    private fun act(change: suspend (AccountsRepository) -> AccountResult<*>) {
        val accounts = workspace.value?.accounts ?: return
        val visit = local.value.visit
        local.update { it.copy(sheet = null, question = null, notice = null) }
        viewModelScope.launch {
            val refusal = AccountsMapping.refusal(change(accounts))
            answer(visit) { it.copy(notice = refusal) }
        }
    }

    private fun answer(visit: Int, change: (Local) -> Local) = local.update { if (it.visit == visit) change(it) else it }

    private fun startAdd() {
        val ws = workspace.value ?: return
        val offered = AccountProvider.entries.filter { p ->
            ws.accounts?.loaded(p) != null && ws.agentEntries.value.any { it.configId == p.configId && it.ready }
        }
        val first = offered.firstOrNull() ?: return
        local.update { it.copy(sheet = AccountSheet.Add(offered, first), notice = null, unanswered = null) }
    }

    private fun saveName() {
        when (val sheet = local.value.sheet) {
            is AccountSheet.Add -> if (!sheet.saving) add(sheet)
            is AccountSheet.Rename -> if (!sheet.saving) rename(sheet)
            else -> Unit
        }
    }

    private fun add(sheet: AccountSheet.Add) {
        val name = sheet.name.trim()
        if (name.isEmpty()) return editAdd { it.copy(error = AccountsCopy.NAME_EMPTY) }
        val ws = workspace.value ?: return
        val accounts = ws.accounts ?: return
        val visit = local.value.visit
        val adding = local.value.unanswered?.takeIf { it.provider == sheet.provider && it.name == name }
            ?: Adding(sheet.provider, name, CommandId(randomUuid()))
        editAdd { it.copy(saving = true, error = null) }
        viewModelScope.launch {
            val result = accounts.add(sheet.provider, name, adding.command)
            if (local.value.visit != visit) return@launch
            if (result is AccountResult.Done) {
                // Closed while it was being added: the account is there and waits, signed out.
                if (local.value.sheet !is AccountSheet.Add) return@launch
                local.update { it.copy(sheet = null) }
                signIn(ws, sheet.provider, result.value, name)
            } else {
                local.update { it.copy(unanswered = adding.takeIf { result is AccountResult.Failed && result.code == null }) }
                editAdd { it.copy(saving = false, error = AccountsMapping.refusal(result)) }
            }
        }
    }

    private fun rename(sheet: AccountSheet.Rename) {
        val name = sheet.name.trim()
        if (name.isEmpty()) return editRename { it.copy(error = AccountsCopy.NAME_EMPTY) }
        val accounts = workspace.value?.accounts ?: return
        val visit = local.value.visit
        editRename { it.copy(saving = true, error = null) }
        viewModelScope.launch {
            val refusal = AccountsMapping.refusal(accounts.rename(sheet.provider, AccountId(sheet.accountId), name))
            answer(visit) { l ->
                val open = l.sheet as? AccountSheet.Rename
                when {
                    open?.accountId == sheet.accountId -> l.copy(sheet = refusal?.let { open.copy(saving = false, error = it) })
                    refusal != null -> l.copy(notice = refusal)
                    else -> l
                }
            }
        }
    }

    private fun askRemove() {
        val open = local.value.sheet as? AccountSheet.Open ?: return
        val ws = workspace.value ?: return
        val shown = ws.accounts?.loaded(open.provider) ?: return
        val id = AccountId(open.account.id)
        val projects = ws.projects.value.projects.count { shown.ownAccountOf(it.id)?.id == id }
        // The host falls back to the built-in account when the default itself goes.
        val next = shown.accounts.firstOrNull { it.builtin }?.takeIf { open.account.isDefault }?.let { find(open.provider, it.id.value) }
        local.update { it.copy(sheet = null, question = AccountQuestion.Remove(open.provider, open.account, projects, next)) }
    }

    private fun confirm() {
        when (val question = local.value.question) {
            is AccountQuestion.Remove -> act { it.remove(question.provider, AccountId(question.account.id)) }
            is AccountQuestion.SwitchAtLimit -> act { it.setAutoSwitch(question.provider, true) }
            null -> Unit
        }
    }

    private fun checkUsage(id: String) {
        val accounts = workspace.value?.accounts ?: return
        if (local.value.checking != null) return
        val visit = local.value.visit
        local.update { it.copy(sheet = null, notice = null, checking = id) }
        viewModelScope.launch {
            val refusal = AccountsMapping.refusal(accounts.checkUsage(AccountId(id)))
            answer(visit) { it.copy(checking = null, notice = refusal) }
        }
    }

    private fun signIn(provider: AccountProvider, id: String) {
        val ws = workspace.value ?: return
        val account = ws.accounts?.loaded(provider)?.find(AccountId(id)) ?: return
        local.update { it.copy(sheet = null, notice = null) }
        signIn(ws, provider, account.id, account.name)
    }

    private fun signIn(ws: HostWorkspace, provider: AccountProvider, id: AccountId, name: String) =
        signIn.start(SignInTarget(ws, computer.value?.name.orEmpty(), provider.configId, provider.label, id, name))

    /** The first working login of an agent whose own one never worked is the one new chats need. */
    private fun signedIn(target: SignInTarget) {
        if (workspace.value !== target.ws) return
        val provider = target.provider ?: return
        val accounts = target.ws.accounts ?: return
        val account = target.account ?: return
        val default = accounts.loaded(provider)?.default ?: return
        if (default.id != account && default.signIn == SignInState.SignedOut) act { it.setDefault(provider, account) }
    }

    private fun editAdd(change: (AccountSheet.Add) -> AccountSheet.Add) =
        local.update { l -> (l.sheet as? AccountSheet.Add)?.let { l.copy(sheet = change(it)) } ?: l }

    private fun editRename(change: (AccountSheet.Rename) -> AccountSheet.Rename) =
        local.update { l -> (l.sheet as? AccountSheet.Rename)?.let { l.copy(sheet = change(it)) } ?: l }
}
