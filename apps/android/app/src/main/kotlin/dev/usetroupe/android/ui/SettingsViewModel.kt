package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.core.data.session.AppearanceMode
import dev.usetroupe.android.core.data.session.AppearanceSettings
import dev.usetroupe.android.core.data.session.ConnectionSettings
import dev.usetroupe.android.core.data.workspace.BugReportOutcome
import dev.usetroupe.android.core.data.workspace.BugReportText
import dev.usetroupe.android.core.data.workspace.PhoneDiagnostics
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.feature.settings.BugReportStage
import dev.usetroupe.android.feature.settings.BugReportUi
import dev.usetroupe.android.feature.settings.ProjectRename
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.feature.settings.SettingsProject
import dev.usetroupe.android.feature.settings.SettingsUiState
import dev.usetroupe.android.feature.settings.ThemeChoice
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.HostWorkspace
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

    data object Notifications : SettingsNav

    data class OpenUrl(val url: String) : SettingsNav
}

/** What Settings shows that is not a setting of its own. */
data class AboutThisPhone(val deviceName: String, val version: String, val build: String = "", val os: String = "Android")

/**
 * Settings (mockup `b-settings`): the Connect account and sign out, the computers, the shown
 * project's name, the theme, the plain LAN switch, the version, the connection log and Report a
 * bug. [computers] is the hosts model's own list, mapped by the caller; [workspace] is the shown
 * computer, which renames the project and files bug reports.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class SettingsViewModel(
    private val settings: ConnectionSettings,
    private val hosts: HostsPort,
    private val appearance: AppearanceSettings,
    private val about: AboutThisPhone,
    private val computers: Flow<List<SettingsComputer>> = flowOf(emptyList()),
    private val workspace: StateFlow<HostWorkspace?> = MutableStateFlow(null),
    /** The dictation language by name; null when the phone has no recognizer. */
    dictationLanguage: Flow<String?> = flowOf(null),
    notifications: Flow<String> = flowOf(SettingsCopy.NOTIFICATIONS_NONE),
    private val connectionReport: () -> String,
) : ViewModel() {
    private val local = MutableStateFlow(Local())

    private val project: Flow<SettingsProject?> = workspace.flatMapLatest { ws ->
        ws?.projects?.map(::shownProject) ?: flowOf(null)
    }

    private val cards: Flow<Boolean?> = workspace.flatMapLatest { ws -> ws?.cards ?: flowOf(null) }

    private val base = combine(settings.allowCleartextDirect, appearance.mode, hosts.account, computers, project) { cleartext, mode, account, list, shown ->
        SettingsUiState(
            signedIn = account.signedIn,
            connectLogin = account.login.takeIf { account.signedIn },
            computers = list,
            project = shown,
            theme = mode.choice,
            allowCleartextDirect = cleartext,
            version = about.version,
            build = about.build,
        )
    }

    val state: StateFlow<SettingsUiState> = combine(base, local, dictationLanguage, cards, notifications) { s, l, language, cards, notifications ->
        s.copy(
            notifications = notifications,
            cards = cards,
            cardsNotSaved = l.cardsNotSaved,
            dictationLanguage = language,
            choosingDictationLanguage = l.choosingDictationLanguage,
            logCopied = l.logCopied,
            signingOut = l.signingOut,
            projectRename = l.projectRename,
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

    fun onEvent(event: SettingsEvent) {
        when (event) {
            SettingsEvent.Back -> {
                local.update { it.copy(logCopied = false, projectRename = null, cardsNotSaved = false) }
                _nav.tryEmit(SettingsNav.Back)
            }
            SettingsEvent.OpenComputers -> _nav.tryEmit(SettingsNav.Computers)
            SettingsEvent.OpenNotifications -> _nav.tryEmit(SettingsNav.Notifications)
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
            SettingsEvent.StartProjectRename -> state.value.project?.let { p -> local.update { it.copy(projectRename = ProjectRename(p.name)) } }
            is SettingsEvent.ProjectNameChange -> local.update { l -> l.copy(projectRename = l.projectRename?.copy(value = event.value, error = null)) }
            SettingsEvent.CancelProjectRename -> local.update { it.copy(projectRename = null) }
            SettingsEvent.SaveProjectRename -> saveProjectRename()
            SettingsEvent.OpenBugReport -> local.update { it.copy(bugReport = BugReportUi()) }
            is SettingsEvent.BugTitleChange -> editReport { it.copy(title = event.value, error = null) }
            is SettingsEvent.BugDescriptionChange -> editReport { it.copy(description = event.value) }
            SettingsEvent.SubmitBugReport -> submitReport()
            SettingsEvent.OpenFiledIssue -> (local.value.bugReport?.stage as? BugReportStage.Filed)?.let { _nav.tryEmit(SettingsNav.OpenUrl(it.issueUrl)) }
            SettingsEvent.CloseBugReport -> if (local.value.bugReport?.stage != BugReportStage.Sending) local.update { it.copy(bugReport = null) }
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
        local.update { it.copy(cardsNotSaved = false) }
        viewModelScope.launch {
            val saved = ws.setCards(on)
            local.update { it.copy(cardsNotSaved = !saved) }
        }
    }

    private fun saveProjectRename() {
        val rename = local.value.projectRename ?: return
        if (rename.saving) return
        val project = state.value.project ?: return
        val name = rename.value.trim()
        if (name.isEmpty()) {
            local.update { it.copy(projectRename = rename.copy(error = SettingsCopy.PROJECT_NAME_EMPTY)) }
            return
        }
        val ws = workspace.value ?: return
        local.update { it.copy(projectRename = rename.copy(saving = true, error = null)) }
        viewModelScope.launch {
            when (val result = ws.renameProject(ProjectId(project.id), name)) {
                RenameProjectResult.Renamed -> local.update { it.copy(projectRename = null) }
                is RenameProjectResult.Failed -> local.update { l ->
                    l.copy(projectRename = l.projectRename?.copy(saving = false, error = result.message ?: "The computer did not rename it."))
                }
            }
        }
    }

    private fun editReport(change: (BugReportUi) -> BugReportUi) {
        local.update { l -> l.copy(bugReport = l.bugReport?.takeIf { it.stage == BugReportStage.Editing }?.let(change) ?: l.bugReport) }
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
        val cardsNotSaved: Boolean = false,
        val projectRename: ProjectRename? = null,
        val bugReport: BugReportUi? = null,
    )

    private companion object {
        fun shownProject(state: ProjectsState): SettingsProject? =
            state.activeProject?.let { SettingsProject(it.id.value, it.name, it.path) }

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
