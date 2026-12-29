package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.data.session.AppearanceMode
import dev.usetroupe.android.core.data.session.AppearanceSettings
import dev.usetroupe.android.core.data.session.ConnectionSettings
import dev.usetroupe.android.core.data.workspace.BugReportOutcome
import dev.usetroupe.android.core.data.workspace.BugReportText
import dev.usetroupe.android.core.data.workspace.PhoneDiagnostics
import dev.usetroupe.android.feature.settings.BugReportStage
import dev.usetroupe.android.feature.settings.BugReportUi
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.feature.settings.SettingsLink
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.feature.settings.SettingsUiState
import dev.usetroupe.android.feature.settings.ThemeChoice
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

sealed interface SettingsNav {
    data object Back : SettingsNav

    /** Every computer is forgotten: the gate shows sign in. */
    data object SignedOut : SettingsNav

    data object Computers : SettingsNav

    data object Account : SettingsNav

    data object About : SettingsNav

    /** The page behind a row. */
    data class Open(val link: SettingsLink) : SettingsNav

    data class OpenUrl(val url: String) : SettingsNav
}

/** What Settings shows that is not a setting of its own. */
data class AboutThisPhone(val deviceName: String, val version: String, val build: String = "", val os: String = "Android")

/**
 * Settings and the parts every page of it shares: who is signed in, the computer in use and whether
 * this phone may change it, and what this phone keeps for itself. A page with its own data has its
 * own model.
 *
 * @param computers the hosts model's own list, mapped by the caller
 * @param rows the rows of the computer that open a page, each with the source of its value
 * @param phoneRows the same for this phone
 */
@OptIn(ExperimentalCoroutinesApi::class)
class SettingsViewModel(
    private val settings: ConnectionSettings,
    private val hosts: HostsPort,
    private val sessions: SessionPort,
    private val appearance: AppearanceSettings,
    private val about: AboutThisPhone,
    computers: Flow<List<SettingsComputer>> = flowOf(emptyList()),
    rows: Map<SettingsLink, ComputerRowSource> = emptyMap(),
    phoneRows: Map<SettingsLink, Flow<SettingsRow?>> = emptyMap(),
    /** The dictation language by name; null when the phone has no recognizer. */
    dictationLanguage: Flow<String?> = flowOf(null),
    private val connectionReport: () -> String,
) : ViewModel() {
    /** The computer in use, which every page of the first part is about. */
    val workspace: StateFlow<HostWorkspace?> get() = sessions.workspace

    /** The devices of the computer in use, by its id, once it listed them. */
    private val devices: Flow<Map<String, List<ComputerDevice>>> = sessions.workspace.flatMapLatest { ws ->
        ws?.devices?.state?.map { if (it is DevicesState.Ready) mapOf(ws.hostId to it.devices) else emptyMap() } ?: flowOf(emptyMap())
    }

    /** Its name and state, and why this phone cannot change it. Null with no computer in use. */
    val computer: StateFlow<SettingsComputer?> =
        combine(computers, sessions.links, sessions.deviceChanges, devices) { list, links, changes, devices ->
            list.firstOrNull { it.inUse }?.let { shown ->
                val link = links[shown.id] as? LinkState.Connected
                val phone = devices[shown.id]?.firstOrNull { it.id.value == link?.deviceId }
                shown.copy(
                    // A drop does not take the card away, which would move every row twice.
                    watch = if (links[shown.id]?.mayWrite == false) SettingsMapping.watchOnly(changes[shown.id], shown.name) else null,
                    mayApprove = phone?.mayApprove != false,
                )
            }
        }.stateIn(viewModelScope, SharingStarted.Eagerly, null)

    /** The rows that open a page, by link. Read only while a screen shows them. */
    val rows: StateFlow<Map<SettingsLink, SettingsRow>> =
        combine(ComputerRows(sessions, rows).values, phoneRows(phoneRows)) { ofComputer, ofPhone -> ofComputer + ofPhone }
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), (rows.keys + phoneRows.keys).associateWith { SettingsRow() })

    private val local = MutableStateFlow(Local())

    private val cards: Flow<Boolean?> = workspace.flatMapLatest { ws ->
        ws?.let { combine(it.cards, it.cardsKnown) { on, known -> on.takeIf { known } } } ?: flowOf(null)
    }

    private val base = combine(settings.allowCleartextDirect, appearance.mode, hosts.account, hosts.hosts, computer) { cleartext, mode, account, saved, shown ->
        SettingsUiState(
            signedIn = account.signedIn,
            connectLogin = account.login.takeIf { account.signedIn },
            hasComputers = !saved.isNullOrEmpty(),
            computer = shown,
            theme = mode.choice,
            allowCleartextDirect = cleartext,
            version = about.version,
            build = about.build,
        )
    }

    val state: StateFlow<SettingsUiState> = combine(base, local, dictationLanguage, cards) { s, l, language, cards ->
        s.copy(
            cards = cards,
            cardsNotSaved = l.cardsNotSavedOn != null && l.cardsNotSavedOn == workspace.value?.hostId,
            dictationLanguage = language,
            choosingDictationLanguage = l.choosingDictationLanguage,
            logCopied = l.logCopied,
            signingOut = l.signingOut,
            bugReport = l.bugReport,
        )
    }.stateIn(
        viewModelScope,
        SharingStarted.Eagerly,
        SettingsUiState(
            allowCleartextDirect = settings.allowCleartextDirect.value,
            theme = appearance.mode.value.choice,
            version = about.version,
            build = about.build,
        ),
    )

    private val _nav = MutableSharedFlow<SettingsNav>(extraBufferCapacity = 4, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<SettingsNav> = _nav.asSharedFlow()

    private val _clipboard = MutableSharedFlow<String>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Text the screen puts on the clipboard. */
    val clipboard: SharedFlow<String> = _clipboard.asSharedFlow()

    /** The user came to Settings: what went wrong on an earlier visit is over. */
    fun onOpened() = local.update { it.copy(cardsNotSavedOn = null) }

    fun onEvent(event: SettingsEvent) {
        when (event) {
            SettingsEvent.Back -> _nav.tryEmit(SettingsNav.Back)
            is SettingsEvent.Open -> _nav.tryEmit(SettingsNav.Open(event.link))
            SettingsEvent.OpenAccount -> _nav.tryEmit(SettingsNav.Account)
            SettingsEvent.OpenComputers -> _nav.tryEmit(SettingsNav.Computers)
            SettingsEvent.OpenAbout -> {
                local.update { it.copy(logCopied = false) }
                _nav.tryEmit(SettingsNav.About)
            }
            SettingsEvent.AskForAccess -> computer.value?.let { sessions.askToMakeChanges(it.id) }
            is SettingsEvent.AllowCleartextDirect -> viewModelScope.launch { settings.setAllowCleartextDirect(event.allowed) }
            is SettingsEvent.SetCards -> setCards(event.on)
            is SettingsEvent.SetTheme -> viewModelScope.launch { appearance.setMode(event.theme.mode) }
            SettingsEvent.OpenDictationLanguage -> local.update { it.copy(choosingDictationLanguage = true) }
            SettingsEvent.CloseDictationLanguage -> local.update { it.copy(choosingDictationLanguage = false) }
            SettingsEvent.CopyConnectionLog -> {
                _clipboard.tryEmit(connectionReport())
                local.update { it.copy(logCopied = true) }
            }
            SettingsEvent.SignOut -> signOut()
            SettingsEvent.OpenBugReport -> local.update { it.copy(bugReport = it.unsentReport ?: BugReportUi(), unsentReport = null) }
            is SettingsEvent.BugTitleChange -> editReport { it.copy(title = event.value, error = null) }
            is SettingsEvent.BugDescriptionChange -> editReport { it.copy(description = event.value) }
            SettingsEvent.SubmitBugReport -> submitReport()
            SettingsEvent.OpenFiledIssue -> (local.value.bugReport?.stage as? BugReportStage.Filed)?.let { _nav.tryEmit(SettingsNav.OpenUrl(it.issueUrl)) }
            SettingsEvent.CloseBugReport -> closeReport()
        }
    }

    /** Signs out of Connect, then forgets every computer with its keys and cached chats. */
    private fun signOut() {
        if (local.value.signingOut) return
        local.update { it.copy(signingOut = true) }
        viewModelScope.launch {
            try {
                hosts.signOut()
                hosts.hosts.value.orEmpty().forEach { hosts.remove(it.hostId) }
            } finally {
                local.update { it.copy(signingOut = false) }
            }
            _nav.emit(SettingsNav.SignedOut)
        }
    }

    private fun setCards(on: Boolean) {
        val ws = workspace.value ?: return
        local.update { it.copy(cardsNotSavedOn = null) }
        viewModelScope.launch {
            val saved = ws.setCards(on)
            local.update {
                when {
                    !saved -> it.copy(cardsNotSavedOn = ws.hostId)
                    it.cardsNotSavedOn == ws.hostId -> it.copy(cardsNotSavedOn = null)
                    else -> it
                }
            }
        }
    }

    private fun editReport(change: (BugReportUi) -> BugReportUi) {
        local.update { l -> l.copy(bugReport = l.bugReport?.takeIf { it.stage == BugReportStage.Editing }?.let(change) ?: l.bugReport) }
    }

    private fun closeReport() = local.update { l ->
        val report = l.bugReport ?: return@update l
        when (report.stage) {
            BugReportStage.Sending -> l
            BugReportStage.Editing -> l.copy(bugReport = null, unsentReport = report.copy(error = null))
            is BugReportStage.Filed, is BugReportStage.CopiedInstead -> l.copy(bugReport = null)
        }
    }

    /**
     * The web dialog's submit (`ReportBugDialog.tsx`): the computer files it with `gh`; when it
     * cannot (no `gh`, refused, no answer), the report goes on the clipboard and the prefilled
     * issue page opens.
     */
    private fun submitReport() {
        val report = local.value.bugReport ?: return
        if (report.stage != BugReportStage.Editing) return
        val title = report.title.trim()
        if (title.isEmpty()) {
            local.update { it.copy(bugReport = report.copy(error = SettingsCopy.BUG_TITLE_EMPTY)) }
            return
        }
        local.update { it.copy(bugReport = report.copy(stage = BugReportStage.Sending, error = null)) }
        viewModelScope.launch {
            val api = workspace.value?.bugReports
            val phone = PhoneDiagnostics(about.version + about.build.takeIf { it.isNotEmpty() }?.let { " ($it)" }.orEmpty(), about.os, connectionReport())
            val body = BugReportText.markdown(title, report.description, phone, api?.collect())
            val stage = when (val outcome = api?.submit(title, body) ?: BugReportOutcome.NotFiled(null)) {
                is BugReportOutcome.Submitted -> BugReportStage.Filed(outcome.issueUrl)
                is BugReportOutcome.NotFiled -> {
                    _clipboard.tryEmit(body)
                    _nav.tryEmit(SettingsNav.OpenUrl(BugReportText.issueUrl(title, body)))
                    BugReportStage.CopiedInstead(outcome.reason)
                }
            }
            local.update { l -> l.copy(bugReport = l.bugReport?.copy(stage = stage)) }
        }
    }

    private data class Local(
        val choosingDictationLanguage: Boolean = false,
        val logCopied: Boolean = false,
        val signingOut: Boolean = false,
        /** The computer that refused the last change of the cards setting. */
        val cardsNotSavedOn: String? = null,
        val bugReport: BugReportUi? = null,
        /** What was typed in a report that was closed and not sent, for the next time. */
        val unsentReport: BugReportUi? = null,
    )

    private companion object {
        val AppearanceMode.choice: ThemeChoice
            get() = when (this) {
                AppearanceMode.System -> ThemeChoice.System
                AppearanceMode.Dark -> ThemeChoice.Dark
                AppearanceMode.Light -> ThemeChoice.Light
            }

        val ThemeChoice.mode: AppearanceMode
            get() = when (this) {
                ThemeChoice.System -> AppearanceMode.System
                ThemeChoice.Dark -> AppearanceMode.Dark
                ThemeChoice.Light -> AppearanceMode.Light
            }
    }
}
