package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.TargetDrafts
import dev.usetroupe.android.feature.chat.composer.AssistLocal
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.AgentOption
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.feature.chat.composer.LauncherBanner
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherProject
import dev.usetroupe.android.feature.chat.composer.LauncherRecentChat
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.feature.chat.composer.LauncherUiState
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import dev.usetroupe.android.feature.chat.composer.ModelSheetRoute
import dev.usetroupe.android.feature.chat.composer.RecentStatus
import dev.usetroupe.android.feature.chat.composer.reduce
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import dev.usetroupe.android.feature.projects.shell.RowStatus
import dev.usetroupe.android.feature.projects.shell.ShellTitles
import dev.usetroupe.android.feature.projects.shell.rowTime
import dev.usetroupe.android.session.HostWorkspace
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
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonPrimitive

/** Where the launcher goes next. */
sealed interface LauncherNav {
    data object Close : LauncherNav

    /** Send: show the chat that is starting ([LauncherViewModel.starts]) in place of the launcher. */
    data class Starting(val startId: String) : LauncherNav

    /** A recent chat was tapped: show it in place of the launcher. */
    data class OpenChat(val chatId: String) : LauncherNav
}

/** The model and effort picked for the next chat on [agentId]; null keeps what its last chat ran with. */
private data class Picks(val agentId: String, val modelId: String? = null, val effort: String? = null)

private data class LauncherLocal(
    /** Null: a quick chat. */
    val projectId: String? = null,
    val draft: ComposerDraft = ComposerDraft(),
    val sheet: LauncherSheet? = null,
    val agentKey: String? = null,
    val picks: Picks? = null,
    val pickerOpen: Boolean = false,
    val pickerPath: List<ModelSheetRoute> = emptyList(),
    val pickerQuery: String = "",
    val error: String? = null,
    /** Where a new chat that did not start left its message, when that is not the composer on screen. */
    val savedIn: String? = null,
    val assist: AssistLocal = AssistLocal(),
) {
    /** The picks made on [agentId]. A computer without that agent shows another one, which takes none of them. */
    fun picksOn(agentId: String): Picks = picks?.takeIf { it.agentId == agentId } ?: Picks(agentId)

    val field: TargetDrafts.Field get() = TargetDrafts.Field(projectId, draft)

    /** Shows [draft], which nobody typed here just now. */
    fun showing(draft: ComposerDraft): LauncherLocal = copy(draft = draft, assist = assist.copy(untouched = true))
}

private data class LauncherData(
    val projects: ProjectsState = ProjectsState(),
    val entries: List<ComposerAgentEntry> = emptyList(),
    val chats: List<ChatSummary> = emptyList(),
)

/** What [chatId] on [host] runs with. */
private data class LastUsed(val host: HostWorkspace, val chatId: SessionId, val controls: SessionControls)

private val SessionControls.known: Boolean get() = modelChoices.isNotEmpty() || thoughtLevelOption != null

/**
 * The last chat's model and effort with this launcher's picks over them. Its mode and switches stay
 * behind: a new chat starts on the agent's own mode, so Bypass is never carried over unseen.
 */
private fun SessionControls.beforeStart(picks: Picks): SessionControls {
    val model = picks.modelId?.takeIf { id -> modelChoices.any { it.first == id } }
    val effortId = thoughtLevelOption?.id
    val effort = picks.effort?.takeIf { value -> thoughtLevelOption?.flatOptions.orEmpty().any { it.value == value } }
    return SessionControls(
        models = models?.let { it.copy(currentModelId = model ?: it.currentModelId) },
        configOptions = listOfNotNull(modelOption, thoughtLevelOption).map { option ->
            val pick = if (option.id == effortId) effort else model
            if (pick == null) option else option.copy(currentValue = JsonPrimitive(pick))
        },
    )
}

/**
 * The new-chat launcher: pick a project and an agent, type, Send. Nothing is created until
 * Send ([LauncherEvent.Launch]); then W2 `newChat` spawns (or reuses) the agent, creates the
 * session and sends the draft as its first prompt. Never an empty chat first: until then the chat
 * is a [ChatStart], which the chat screen shows with the message in it. Above the
 * composer it lists the target's latest chats from the chat index the shell reads too. Home's
 * composer runs on the same state.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class LauncherViewModel(
    private val sessions: SessionPort,
    private val clock: () -> Long = System::currentTimeMillis,
    /** The shown computer's name, for the hero line and the strip. */
    computerName: Flow<String?> = flowOf(null),
    /** Keeps the unsent message of each project, and of none, while the app is closed. */
    private val drafts: DraftKeeper? = null,
) : ViewModel() {
    private val local = MutableStateFlow(LauncherLocal())
    private val targets = drafts?.let {
        TargetDrafts(it, host = { sessions.activeHostId.value }, field = { local.value.field }) { draft -> local.update { l -> l.showing(draft) } }
    }

    init {
        if (targets != null) viewModelScope.launch { targets.keep(local.map { it.field }.distinctUntilChanged()) }
    }

    private val _nav = MutableSharedFlow<LauncherNav>(extraBufferCapacity = 4, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<LauncherNav> = _nav.asSharedFlow()

    private val _starts = MutableStateFlow<Map<String, ChatStart>>(emptyMap())

    /**
     * The new chats on their way, by [ChatStart.id]. One that failed leaves, with its draft back in
     * the launcher; one that started stays until the next one does, so its screen can find its chat.
     */
    val starts: StateFlow<Map<String, ChatStart>> = _starts.asStateFlow()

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
        local.map { if (it.assist.untouched) ComposerDraft() else it.draft },
    )

    /** The picked project's current branch (`POST /git/commit-context`); null off a repository. */
    private val branch: Flow<String?> = combine(sessions.workspace, data, local.map { it.projectId }) { ws, d, projectId ->
        ws to projectId?.let { id -> d.projects.projects.firstOrNull { it.id.value == id } }?.path
    }.distinctUntilChanged().mapLatest { (ws, path) ->
        if (ws == null || path == null) null else (ws.files.commitContext(path) as? WorkspaceResult.Ok)?.value?.branch
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    /**
     * What the picked agent's newest chat on this host runs with. The host lists an agent's models
     * only with a session, so this is what lets the pill name the model and effort before Send.
     */
    private val lastUsed: StateFlow<LastUsed?> = combine(sessions.workspace, data, local.map { it.agentKey }.distinctUntilChanged()) { ws, d, key ->
        ws to newestChat(d.chats, selectedEntry(d.entries, key))
    }.distinctUntilChanged().transformLatest<_, LastUsed?> { (ws, chatId) ->
        if (ws == null || chatId == null) {
            emit(null)
            return@transformLatest
        }
        // The phone keeps the controls of a chat it closed, and they no longer follow the host, so
        // they only fill in until the stored ones arrive.
        val held = ws.controls(chatId)
        val first = held.value
        if (first.known) emit(LastUsed(ws, chatId, first))
        val stored = ws.storedControls(chatId)?.takeIf { it.known }
        if (stored != null || !first.known) emit(stored?.let { LastUsed(ws, chatId, it) })
        emitAll(held.dropWhile { it == first }.filter { it.known }.map { LastUsed(ws, chatId, it) })
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    private val hostFacts = combine(computerName, branch, lastUsed) { computer, branch, last -> Triple(computer, branch, last) }

    private val menus = combine(assistSource.skills, assistSource.files) { skills, files -> skills to files }

    val state: StateFlow<LauncherUiState> = combine(data, local, sessions.workspace, menus, hostFacts) { d, l, ws, (skills, files), (computer, branch, last) ->
        stateOf(d, l, connected = ws != null, skills = skills, files = files, last = last?.takeIf { it.host === ws }).copy(computerName = computer, branch = branch)
    }.combine(_starts) { state, starts ->
        state.copy(starting = starts.values.any { it.startedAs == null })
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), LauncherUiState(projectName = null, picker = ChatViewModel.emptyPicker()))

    /**
     * Opens the launcher on [projectId], or a quick chat when null, with the draft that waits there
     * ([TargetDrafts]). The agent, model and effort picks follow. A [draft] replaces the waiting one,
     * as a starter does.
     */
    fun open(projectId: String?, draft: String? = null) {
        if (opened && local.value.projectId == projectId && draft == null) {
            local.update { it.showing(it.draft) }
            return
        }
        if (draft != null) targets?.replaced(projectId)
        target(projectId) { kept -> draft?.let(::ComposerDraft) ?: kept }
    }

    /**
     * Home is on screen and now starts chats in [projectId]: its project arrived, or a chip was
     * tapped. Words typed on Home before that have no project yet, so they go along.
     */
    fun turnHome(projectId: String?) {
        val now = local.value.projectId
        when {
            now == projectId -> Unit
            now == null && targets?.typed == true -> onEvent(LauncherEvent.PickProject(projectId))
            else -> open(projectId)
        }
    }

    /** Opens the launcher on [projectId] with [file] picked after what is already typed there. */
    fun mention(projectId: String, file: FileMention) = target(projectId) { it.pickAtEnd(file.token) }

    private fun target(projectId: String?, draft: (ComposerDraft) -> ComposerDraft) {
        opened = true
        val stays = local.value.projectId == projectId
        if (!stays) targets?.leave()
        local.update {
            LauncherLocal(projectId = projectId, agentKey = it.agentKey, picks = it.picks)
                .showing(draft(if (stays) it.draft else ComposerDraft()))
        }
    }

    private var opened = false

    fun onEvent(event: LauncherEvent) {
        // The first tap took the draft; the state behind a second one can still show it.
        if (event == LauncherEvent.Launch && local.value.draft.isBlank) return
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
            is LauncherEvent.Assist -> assistSource.onEvent(event.event)
            LauncherEvent.Close -> _nav.tryEmit(LauncherNav.Close)
            is LauncherEvent.PickProject -> {
                targets?.picked(event.projectId)
                local.update { it.copy(projectId = event.projectId, error = null, savedIn = null) }
            }
            is LauncherEvent.Picker -> when (val e = event.event) {
                is ModelPickerEvent.PickAgent -> local.update { it.copy(agentKey = e.agentId, picks = null, error = null) }
                is ModelPickerEvent.SelectModel -> local.update { it.copy(picks = it.picksOn(current.picker.agentId).copy(modelId = e.modelId)) }
                // Effort is the one option the picker offers before a chat starts.
                is ModelPickerEvent.SetOption -> local.update { it.copy(picks = it.picksOn(current.picker.agentId).copy(effort = e.value)) }
                else -> Unit
            }
            LauncherEvent.Launch -> if (current.canLaunch) {
                when (val composed = current.draft.prompt(current.assist.skills)) {
                    ComposeResult.Empty -> Unit
                    is ComposeResult.MissingSkill -> local.update { it.copy(error = composed.message) }
                    is ComposeResult.Ready -> launch(composed.prompt, current.picker, restore = current.draft)
                }
            }
            // A chat that did not start left its message in the field, so that is what Retry sends.
            is LauncherEvent.BannerActionTapped -> when {
                event.label != "Retry" -> Unit
                local.value.error != null && current.canLaunch -> onEvent(LauncherEvent.Launch)
                else -> viewModelScope.launch { sessions.workspace.value?.refresh() }
            }
            is LauncherEvent.OpenRecent -> _nav.tryEmit(LauncherNav.OpenChat(event.chatId))
            else -> Unit
        }
    }

    /**
     * Starts the chat on exactly what the pill shows ([picker]). The chat shows at once, with
     * [prompt] in it; [restore] comes back to its project when it does not start.
     */
    private fun launch(prompt: OutgoingPrompt, picker: ModelPickerState, restore: ComposerDraft) {
        val ws = sessions.workspace.value ?: return
        val l = local.value
        val entry = selectedEntry(ws.agentEntries.value, l.agentKey) ?: return
        val project = l.projectId?.let { id -> ws.projects.value.projects.firstOrNull { it.id.value == id } }
        val modelId = (picker.models as? ModelListState.Loaded)?.currentModelId
        val effort = picker.options.filterIsInstance<AgentOption.Choice>().firstOrNull()?.let { it.id to JsonPrimitive(it.value) }
        val controls = controlsOf(lastUsed.value?.takeIf { it.host === ws }, ws.chats.value, entry, l)
        val stage = PendingSend.Stage.Starting(TranscriptAgent(entry.name, ChatMapping.logo(entry)))
        val start = ChatStart.of(prompt.pending(PendingSend.newTurn(), restore, stage), project, entry, controls, ws.hostId, clock())
        local.update { it.copy(draft = ComposerDraft(), error = null, savedIn = null) }
        _starts.update { it + (start.id to start) }
        _nav.tryEmit(LauncherNav.Starting(start.id))
        viewModelScope.launch {
            when (val result = ws.newChat(project, entry, prompt.text, modelId, prompt.blocks, effort, start.send.turnId)) {
                is NewChatResult.Started -> {
                    // The new chat runs on the picks, so the pill can follow it from here.
                    local.update { if (it.picks == l.picks) it.copy(picks = null) else it }
                    _starts.update { all -> all.filterValues { it.startedAs == null } + (start.id to start.copy(startedAs = result.chatId)) }
                }
                is NewChatResult.Failed -> failed(start, l.projectId, project?.name, result.message ?: "The agent did not start.")
            }
        }
    }

    /**
     * [start] did not start for [reason]: its message, and what was typed in it since, go back to the
     * composer of [projectId], where it was sent. Only when that one is on screen is there something to try again.
     */
    private suspend fun failed(start: ChatStart, projectId: String?, projectName: String?, reason: String) {
        val back = start.send.restore.backBefore(drafts?.take(start.draftKey) ?: ComposerDraft())
        if (drafts == null || local.value.projectId == projectId) {
            local.update { it.showing(back.backBefore(it.draft)).copy(error = reason, savedIn = null) }
        } else {
            drafts.giveBack(DraftKey.of(projectId), back, start.hostId)
            local.update { if (it.projectId == projectId) it else it.copy(error = null, savedIn = projectName ?: ShellTitles.QUICK_CHAT) }
        }
        _starts.update { it - start.id }
    }

    /** What a new chat on [entry] runs with. Until the newest chat's own controls arrive, [last] can be an older chat's. */
    private fun controlsOf(last: LastUsed?, chats: List<ChatSummary>, entry: ComposerAgentEntry?, l: LauncherLocal): SessionControls =
        last?.takeIf { it.chatId == newestChat(chats, entry) }?.controls?.beforeStart(l.picksOn(entry?.configId.orEmpty())) ?: SessionControls()

    private fun stateOf(d: LauncherData, l: LauncherLocal, connected: Boolean, skills: SkillsLoad, files: FileSearch, last: LastUsed?): LauncherUiState {
        val projects = d.projects
        val entries = d.entries
        val entry = selectedEntry(entries, l.agentKey)
        val project = l.projectId?.let { id -> projects.projects.firstOrNull { it.id.value == id } }
        val picker = ChatMapping.picker(
            agentKey = entry?.configId.orEmpty(),
            agentName = entry?.name ?: "Agent",
            controls = controlsOf(last, d.chats, entry, l),
            entries = entries,
            enabled = connected,
            emptyChat = true,
        ).let { known ->
            known.copy(
                // No chat on this agent yet: it starts on its default model.
                models = if (known.models is ModelListState.Loaded) known.models else ModelListState.UntilStart,
                sheetOpen = l.pickerOpen,
                path = l.pickerPath,
                query = l.pickerQuery,
            )
        }
        val banner = l.error?.let { LauncherBanner.setupFailed(entry?.name ?: "Agent", "Could not start", it) }
            ?: l.savedIn?.let { LauncherBanner.savedIn(it) }
            ?: ChatMapping.banner(entry)
        return LauncherUiState(
            projectName = project?.name,
            picker = picker,
            draft = l.draft,
            enabled = connected,
            agentReady = entry?.ready == true,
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
                canPickProject = true,
                skillsFailure = skills.failure,
                beforeSession = true,
                files = files,
                local = l.assist,
            ),
        )
    }

    companion object {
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
                .filterNot { it.archived }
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

        private fun newestChat(chats: List<ChatSummary>, agent: ComposerAgentEntry?): SessionId? =
            agent?.let { a -> chats.filter { it.agentConfigId == a.configId }.maxByOrNull { it.lastAt }?.id }

        /** The picked agent, else the first ready one, else the first listed. */
        fun selectedEntry(entries: List<ComposerAgentEntry>, key: String?): ComposerAgentEntry? =
            entries.firstOrNull { it.configId == key } ?: entries.firstOrNull { it.ready } ?: entries.firstOrNull()
    }
}
