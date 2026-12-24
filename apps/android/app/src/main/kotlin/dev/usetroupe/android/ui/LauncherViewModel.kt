package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.composer.AssistLocal
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.DEFAULT_MODEL_LABEL
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.feature.chat.composer.LauncherBanner
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherProject
import dev.usetroupe.android.feature.chat.composer.LauncherRecentChat
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.feature.chat.composer.LauncherUiState
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.ModelSheetRoute
import dev.usetroupe.android.feature.chat.composer.RecentStatus
import dev.usetroupe.android.feature.chat.composer.reduce
import dev.usetroupe.android.feature.projects.shell.ComposerTarget
import dev.usetroupe.android.feature.projects.shell.QuickComposerUi
import dev.usetroupe.android.feature.projects.shell.RowStatus
import dev.usetroupe.android.feature.projects.shell.rowTime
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
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Where the launcher goes next. */
sealed interface LauncherNav {
    data object Close : LauncherNav

    /** The chat exists and its first prompt is on its way: show it in place of the launcher. */
    data class Started(val chatId: String) : LauncherNav

    /** A recent chat was tapped: show it in place of the launcher. */
    data class OpenChat(val chatId: String) : LauncherNav

    /** Send failed; the launcher's banner says why, so Home's composer hands over to it. */
    data object Failed : LauncherNav
}

private data class LauncherLocal(
    /** Null: a quick chat. */
    val projectId: String? = null,
    val draft: ComposerDraft = ComposerDraft(),
    val sheet: LauncherSheet? = null,
    val agentKey: String? = null,
    val modelId: String? = null,
    val pickerOpen: Boolean = false,
    val pickerPath: List<ModelSheetRoute> = emptyList(),
    val pickerQuery: String = "",
    val launching: Boolean = false,
    val error: String? = null,
    val assist: AssistLocal = AssistLocal(),
)

private data class LauncherData(
    val projects: ProjectsState = ProjectsState(),
    val entries: List<ComposerAgentEntry> = emptyList(),
    val chats: List<ChatSummary> = emptyList(),
)

/**
 * The new-chat launcher: pick a project and an agent, type, Send. Nothing is created until
 * Send ([LauncherEvent.Launch]); then W2 `newChat` spawns (or reuses) the agent, creates the
 * session and sends the draft as its first prompt. Never an empty chat first. Above the
 * composer it lists the target's latest chats from the chat index the shell reads too.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class LauncherViewModel(
    private val sessions: SessionPort,
    private val clock: () -> Long = System::currentTimeMillis,
    /** The shown computer's name, for the hero line and the strip. */
    computerName: Flow<String?> = flowOf(null),
) : ViewModel() {
    private val local = MutableStateFlow(LauncherLocal())

    private val _nav = MutableSharedFlow<LauncherNav>(extraBufferCapacity = 4, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<LauncherNav> = _nav.asSharedFlow()

    private val data = sessions.workspace.flatMapLatest { ws ->
        if (ws == null) flowOf(LauncherData()) else combine(ws.projects, ws.agentEntries, ws.chats) { p, e, c -> LauncherData(p, e, c) }
    }

    /** Before Send there is no chat, so `@` searches the picked project and skills are the project's. */
    private val assistSource = ComposerAssistSource(
        viewModelScope,
        combine(sessions.workspace, data, local.map { it.projectId }) { ws, d, projectId ->
            val path = projectId?.let { id -> d.projects.projects.firstOrNull { it.id.value == id } }?.path
            AssistTarget(ws, searchRoot = path, skillsRoot = path)
        },
        local.map { it.draft },
    )

    /** The picked project's current branch (`POST /git/commit-context`); null off a repository. */
    private val branch: Flow<String?> = combine(sessions.workspace, data, local.map { it.projectId }) { ws, d, projectId ->
        ws to projectId?.let { id -> d.projects.projects.firstOrNull { it.id.value == id } }?.path
    }.distinctUntilChanged().mapLatest { (ws, path) ->
        if (ws == null || path == null) null else (ws.files.commitContext(path) as? WorkspaceResult.Ok)?.value?.branch
    }

    private val where: Flow<Pair<String?, String?>> = combine(computerName, branch) { c, b -> c to b }

    private val menus = combine(assistSource.skills, assistSource.files) { skills, files -> skills to files }

    val state: StateFlow<LauncherUiState> = combine(data, local, sessions.workspace, menus, where) { d, l, ws, (skills, files), (computer, branch) ->
        stateOf(d, l, connected = ws != null, skills = skills, files = files).copy(computerName = computer, branch = branch)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), LauncherUiState(projectName = null, picker = ChatViewModel.emptyPicker()))

    /**
     * Opens the launcher on [projectId], or a quick chat when null. The draft follows a new target
     * (Home's composer types before it picks where); [draft] replaces it, as a starter does.
     */
    fun open(projectId: String?, draft: String? = null) {
        if (opened && local.value.projectId == projectId && draft == null) return
        opened = true
        local.update {
            LauncherLocal(projectId = projectId, agentKey = it.agentKey, draft = draft?.let(::ComposerDraft) ?: it.draft)
        }
    }

    private var opened = false

    fun onEvent(event: LauncherEvent) {
        val current = state.value
        val next = current.reduce(event)
        local.update { l ->
            l.copy(
                draft = next.draft,
                sheet = next.sheet,
                pickerOpen = next.picker.sheetOpen,
                pickerPath = next.picker.path,
                pickerQuery = next.picker.query,
                assist = next.assist.local,
            )
        }
        when (event) {
            LauncherEvent.Close -> _nav.tryEmit(LauncherNav.Close)
            is LauncherEvent.PickProject -> local.update { it.copy(projectId = event.projectId, error = null) }
            is LauncherEvent.Picker -> when (val e = event.event) {
                is ModelPickerEvent.PickAgent -> local.update { it.copy(agentKey = e.agentId, modelId = null, error = null) }
                is ModelPickerEvent.SelectModel -> local.update { it.copy(modelId = e.modelId) }
                else -> Unit
            }
            LauncherEvent.Launch -> if (current.canLaunch) {
                when (val composed = current.draft.prompt(current.assist.skills)) {
                    ComposeResult.Empty -> Unit
                    is ComposeResult.MissingSkill -> {
                        local.update { it.copy(error = composed.message) }
                        _nav.tryEmit(LauncherNav.Failed)
                    }
                    is ComposeResult.Ready -> launch(composed.prompt)
                }
            }
            is LauncherEvent.BannerActionTapped -> if (event.label == "Retry") viewModelScope.launch { sessions.workspace.value?.refresh() }
            is LauncherEvent.OpenRecent -> _nav.tryEmit(LauncherNav.OpenChat(event.chatId))
            else -> Unit
        }
    }

    private fun launch(prompt: OutgoingPrompt) {
        val ws = sessions.workspace.value ?: return
        val l = local.value
        val entry = selectedEntry(ws.agentEntries.value, l.agentKey) ?: return
        val project = l.projectId?.let { id -> ws.projects.value.projects.firstOrNull { it.id.value == id } }
        local.update { it.copy(launching = true, error = null) }
        viewModelScope.launch {
            when (val result = ws.newChat(project, entry, prompt.text, l.modelId, prompt.blocks)) {
                is NewChatResult.Started -> {
                    local.update { it.copy(launching = false, draft = ComposerDraft()) }
                    _nav.emit(LauncherNav.Started(result.chatId.value))
                }
                is NewChatResult.Failed -> {
                    local.update { it.copy(launching = false, error = result.message ?: "The agent did not start.") }
                    _nav.emit(LauncherNav.Failed)
                }
            }
        }
    }

    private fun stateOf(d: LauncherData, l: LauncherLocal, connected: Boolean, skills: SkillsLoad, files: FileSearch): LauncherUiState {
        val projects = d.projects
        val entries = d.entries
        val entry = selectedEntry(entries, l.agentKey)
        val project = l.projectId?.let { id -> projects.projects.firstOrNull { it.id.value == id } }
        val picker = ChatMapping.picker(
            agentKey = entry?.configId.orEmpty(),
            agentName = entry?.name ?: "Agent",
            controls = SessionControls(),
            entries = entries,
            enabled = connected,
            emptyChat = true,
        ).copy(
            // The host lists models only for a running session; the chat starts on the default.
            label = DEFAULT_MODEL_LABEL,
            models = ModelListState.UntilStart,
            sheetOpen = l.pickerOpen,
            path = l.pickerPath,
            query = l.pickerQuery,
        )
        val banner = l.error?.let { LauncherBanner.setupFailed(entry?.name ?: "Agent", "Could not start", it) }
            ?: ChatMapping.banner(entry)
        return LauncherUiState(
            projectName = project?.name,
            picker = picker,
            draft = l.draft,
            enabled = connected,
            agentReady = entry?.ready == true,
            launching = l.launching,
            banner = banner,
            workspace = null,
            projects = projects.selectable.filter { it.canStartChats }.map { LauncherProject(it.id.value, it.name) },
            projectId = project?.id?.value,
            sheet = l.sheet,
            recent = recentChats(d.chats, entries, project?.id?.value, clock()),
            assist = ComposerAssist(
                projectName = project?.name,
                canMention = project?.path != null,
                skills = skills.skills,
                skillsError = skills.error,
                beforeSession = true,
                files = files,
                local = l.assist,
            ),
        )
    }

    companion object {
        /**
         * Home's one-line composer over the launcher's state. Send stays on with text, so a send
         * the launcher cannot make (agent not ready) opens New chat, where the banner says why.
         */
        fun quick(state: LauncherUiState, target: ComposerTarget): QuickComposerUi = QuickComposerUi(
            text = state.draft.text,
            placeholder = if (state.enabled) target.placeholder else state.placeholder,
            agentName = state.picker.agentName,
            agentLogo = state.picker.agents.firstOrNull { it.id == state.picker.agentId }?.logo,
            enabled = state.enabled,
            canSend = state.enabled && !state.draft.isBlank && !state.launching,
            sending = state.launching,
        )

        /** How many recent chats New chat lists. */
        const val RECENT_LIMIT = 3

        /**
         * The latest chats of [projectId] (quick chats when null), newest first. Title, project and
         * quick from the `chat_history` index, status from `chat_activity`, the agent from
         * `stableAgentNamespace` matched to the catalog (`ShellMapping.homeChats`).
         */
        fun recentChats(chats: List<ChatSummary>, entries: List<ComposerAgentEntry>, projectId: String?, now: Long): List<LauncherRecentChat> {
            val agents = entries.associateBy { it.configId }
            return chats
                .filter { chat -> if (projectId == null) chat.quick else !chat.quick && !chat.legacy && chat.projectId?.value == projectId }
                .sortedByDescending { it.lastAt }
                .take(RECENT_LIMIT)
                .map { chat ->
                    val agent = chat.agentConfigId?.let(agents::get)
                    LauncherRecentChat(
                        id = chat.id.value,
                        title = chat.displayTitle,
                        agentName = agent?.name,
                        agentLogo = agent?.let(ChatMapping::logo),
                        status = when (ShellMapping.status(chat)) {
                            RowStatus.NeedsYou -> RecentStatus.NeedsYou
                            RowStatus.Working -> RecentStatus.Working
                            RowStatus.Failed -> RecentStatus.Failed
                            RowStatus.Idle -> RecentStatus.Done
                        },
                        time = rowTime(chat.lastAt, now).ifEmpty { null },
                    )
                }
        }

        private val ChatSummary.lastAt: Long get() = updatedAt.takeIf { it > 0L } ?: createdAt

        /** The picked agent, else the first ready one, else the first listed. */
        fun selectedEntry(entries: List<ComposerAgentEntry>, key: String?): ComposerAgentEntry? =
            entries.firstOrNull { it.configId == key } ?: entries.firstOrNull { it.ready } ?: entries.firstOrNull()
    }
}
