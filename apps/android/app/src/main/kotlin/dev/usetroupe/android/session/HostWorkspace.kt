package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.connectors.HostConnectors
import dev.usetroupe.android.core.data.connectors.InstallAnswer
import dev.usetroupe.android.core.data.connectors.InstallAnswerResult
import dev.usetroupe.android.core.data.domain.AccountMoves
import dev.usetroupe.android.core.data.domain.AccountsRepository
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.AgentSetup
import dev.usetroupe.android.core.data.domain.ChatLimit
import dev.usetroupe.android.core.data.domain.MoveResult
import dev.usetroupe.android.core.data.domain.Recorded
import dev.usetroupe.android.core.data.domain.RefusedSetting
import dev.usetroupe.android.core.data.domain.SwitchBlock
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.AskResult
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.CloseResult
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.ControlPick
import dev.usetroupe.android.core.data.domain.ControlResult
import dev.usetroupe.android.core.data.domain.DeleteResult
import dev.usetroupe.android.core.data.domain.DevicesApi
import dev.usetroupe.android.core.data.domain.ElicitationReply
import dev.usetroupe.android.core.data.domain.ElicitationResult
import dev.usetroupe.android.core.data.domain.HeldBackgroundCommands
import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.data.domain.HostDomain
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.ListAnswer
import dev.usetroupe.android.core.data.domain.MarkAllReadResult
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.OlderResult
import dev.usetroupe.android.core.data.domain.PermissionResult
import dev.usetroupe.android.core.data.domain.PlaceResult
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectIcon
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.PromptBlocks
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionResult
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.core.data.domain.RenameResult
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.data.domain.StopResult
import dev.usetroupe.android.core.data.domain.SubagentSettingsRepository
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.pageTail
import dev.usetroupe.android.core.data.domain.recorded
import dev.usetroupe.android.core.data.github.GithubApi
import dev.usetroupe.android.core.data.github.HttpGithubApi
import dev.usetroupe.android.core.data.workspace.BugReportApi
import dev.usetroupe.android.core.data.workspace.CardToolsApi
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.HttpWorkspaceApi
import dev.usetroupe.android.core.data.workspace.LinkPreviewApi
import dev.usetroupe.android.core.data.workspace.MediaApi
import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorktreeApi
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StopSubagentPayload
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonPrimitive

/**
 * Everything the screens ask of one connected host: the W2 repositories behind one seam, so the
 * ViewModels are tested against a fake and the production object is a thin pass-through
 * ([DomainWorkspace]). Only the active host has a workspace on screen at a time; switching
 * project goes through [selectProject] and never touches the connection.
 */
interface HostWorkspace {
    val hostId: String
    val projects: StateFlow<ProjectsState>
    val chats: StateFlow<List<ChatSummary>>

    /** The chat index arrived once; until then an empty [chats] is not a first day. */
    val chatsLoaded: StateFlow<Boolean>

    /** The computer itself said which chats there are. Until then [chats] can be what this phone kept, which misses the newest. */
    val chatsLive: StateFlow<Boolean>

    /** [chats] came from a computer that could read its chats, so one that is not there is gone. */
    val chatsComplete: StateFlow<Boolean>
    val agentEntries: StateFlow<List<ComposerAgentEntry>>

    /** The computer listed its agents; until then one that is missing from [agentEntries] may still come. */
    val agentsLoaded: StateFlow<Boolean> get() = Known

    /** The computer is there, but its agents could not be read. [refreshAgents] tries again. */
    val agentsUnread: StateFlow<Boolean> get() = Never

    /** The host's files, search and git routes, over `http.invoke` on this host's `/ws`. */
    val files: WorkspaceApi

    /** The computer's GitHub view of a checkout through its `gh` login, over the same `http.invoke`. */
    val github: GithubApi

    /** Chat link titles and favicons (`POST /link/preview`); null where no host answers them. */
    val linkPreviews: LinkPreviewApi? get() = null

    /** Pictures and videos on the computer's disk (`GET /fs/raw`); null where no host answers them. */
    val media: MediaApi? get() = null

    /** The project's tools for cards in replies (`POST /mcp-servers/call`); null where no host answers them. */
    val cardTools: CardToolsApi? get() = null

    /** The computer's connectors: list, catalog, installs, sign-in and restarts; null where there is no computer to ask. */
    val connectors: HostConnectors? get() = null

    /** The same, as the composer uses them. */
    val composerConnectors: ComposerConnectors? get() = null

    /** The project's branches and worktrees (`/worktree/`); null where no host answers them. */
    val worktrees: WorktreeApi? get() = null

    /** What each agent offers a new chat, by config id, for the agents [loadCatalog] or [askAgent] found one of. */
    val agentCatalogs: StateFlow<Map<String, AgentCatalog>> get() = NO_CATALOGS

    /** Reads what this phone last knew [configId]'s agent offers. */
    suspend fun loadCatalog(configId: String) = Unit

    /**
     * Has [entry]'s agent say what it offers and what [modelId] can be set to, without a chat; a null
     * [modelId] is the one it starts on. The answer is in [agentCatalogs]. Null where no host answers that.
     */
    suspend fun askAgent(project: Project, entry: ComposerAgentEntry, modelId: String? = null): AskResult? = null

    /** Whether more questions for [askAgent] may follow soon, as while the list of models is open. */
    fun keepAsking(open: Boolean) = Unit

    /** Where the history of [chat] does not say what its model can be set to, [controls] shows what [agentCatalogs] has of it. Not while an agent has the chat. */
    fun showKnown(chat: ChatSummary) = Unit

    /** [askAgent] for the model picked in [chat], which has no agent now; then [controls] shows its settings. */
    suspend fun askSettings(chat: ChatSummary, modelId: String): AskResult? = null

    /** Whether replies draw their `openui` blocks as cards: one setting for every device of this computer. */
    val cards: StateFlow<Boolean>

    /** The computer has said how [cards] is set; until then it is only the default. */
    val cardsKnown: StateFlow<Boolean> get() = Known

    /** False when the computer did not save it. */
    suspend fun setCards(on: Boolean): Boolean

    /** Who may open this computer; null where no host answers it. */
    val devices: DevicesApi? get() = null

    /** What each chat asks, does and last said, while someone collects it; empty on an older computer. */
    val chatDetails: StateFlow<Map<SessionId, ChatDetail>> get() = MutableStateFlow(emptyMap())

    /** The uncommitted changes of a project's path or a chat's worktree; null when there is nothing to say. */
    fun changesIn(folder: String): StateFlow<GitDiffStat?> = MutableStateFlow(null)

    /** The icon of a project, null while it has none; asked for while somebody looks. */
    fun projectIcon(project: ProjectId): StateFlow<ProjectIcon?> = MutableStateFlow(null)

    /** The computer has no list to keep pins and the archive in until Troupe was opened on it once. */
    val noLayoutYet: StateFlow<Boolean> get() = MutableStateFlow(false)

    /** The computer keeps that list in a newer form than this app reads: no pin and no archive from here. */
    val newerLayout: StateFlow<Boolean> get() = MutableStateFlow(false)

    /** Pins a chat, or takes the pin away, on every device. */
    suspend fun setPinned(chatId: SessionId, pinned: Boolean): PlaceResult = PlaceResult.Failed(null, null)

    /** Takes a chat out of the lists of every device, or brings it back. */
    suspend fun setArchived(chatId: SessionId, archived: Boolean): PlaceResult = PlaceResult.Failed(null, null)

    /** Marks the unread ones of [chatIds] as read. */
    suspend fun markAllRead(chatIds: Collection<SessionId>): MarkAllReadResult = MarkAllReadResult(0, chatIds.toList())

    /** Picks [option] for a permission of a chat that is not open; null cancels the request. */
    suspend fun answerPermissionAsk(ask: ChatAsk, option: PermissionOption?): ListAnswer = ListAnswer.Lost

    /** Answers a question of a chat that is not open; null dismisses it. */
    suspend fun answerQuestionAsk(ask: ChatAsk, values: List<String>?): ListAnswer = ListAnswer.Lost

    fun selectProject(projectId: ProjectId?)

    /** Re-reads what has no watch: the chat index, live agents and the agent catalog. */
    suspend fun refresh()

    /** With [hostAway] a chat this phone kept shows at once, and catches up when the computer is back. */
    suspend fun openTranscript(chatId: SessionId, hostAway: Boolean = false): StateFlow<TranscriptModel>

    /** [keep] leaves the messages in memory, so the next [openTranscript] shows them at once. */
    fun closeTranscript(chatId: SessionId, keep: Boolean = true)

    suspend fun loadOlder(chatId: SessionId): OlderResult

    fun prompt(chatId: SessionId): StateFlow<PromptState>

    fun controls(chatId: SessionId): StateFlow<SessionControls>

    /** The live agent that owns [chatId], if any. */
    fun agentFor(chatId: SessionId): AgentId?

    /** The agent a message for [chatId] can go to right now. Null also while a [pick] is on its way: [reopen] waits for that. */
    fun readyAgent(chatId: SessionId): AgentId? = agentFor(chatId)

    /** [chatId]'s background commands from the owning agent's `list_agents` entry. */
    fun backgroundCommands(chatId: SessionId): HeldBackgroundCommands? = null

    /**
     * [blocks] carry the composer's attachments, mentions and skills when the prompt has any. A chat
     * that still owes the handoff of an agent switch sends it in front of the draft. The host echoes
     * the prompt under [turnId], unless the chat was busy and it had to queue.
     */
    fun submit(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks?, turnId: TurnId): SubmitResult

    /** [chatId]'s live agent takes a message into its running turn (`_meta.steering.supported`). */
    fun canSteer(chatId: SessionId): Flow<Boolean> = flowOf(false)

    /** Sends the message [id] into the running turn; null when none runs, so it is a normal prompt. */
    fun steer(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks?, id: TurnId): SubmitResult? = null

    /** [steer] for a message that waits in the queue. */
    fun steerQueued(chatId: SessionId, queuedId: String) = Unit

    /** [chatId]'s agent switch (`AgentSwitches`); the flow is stable per chat. */
    fun switchState(chatId: SessionId): StateFlow<SwitchState>

    /** Settings an agent did not take, of chats that went on without them. */
    val refusedSettings: SharedFlow<RefusedSetting>

    /** What each switch send or cancel came to. */
    val switchOutcomes: SharedFlow<SwitchOutcome>

    /** Points [chatId]'s next send at [target]; a returned block left it unarmed. */
    fun armSwitch(chatId: SessionId, target: SwitchTarget, gate: SwitchGateInputs): SwitchBlock?

    fun cancelSwitch(chatId: SessionId)

    /** Runs [chatId]'s armed switch with [draft] as the new agent's first message, echoed under [turnId]. */
    fun runSwitch(chatId: SessionId, draft: OutgoingPrompt, gate: SwitchGateInputs, turnId: TurnId)

    fun cancelQueued(chatId: SessionId, queuedId: String)

    fun moveQueued(chatId: SessionId, queuedId: String, toIndex: Int)

    suspend fun stop(chatId: SessionId): StopResult

    suspend fun answerPermission(requestId: String, agentId: AgentId?, optionId: String?): PermissionResult

    /**
     * Answers an agent question: [values] are the picked option values plus at most one typed
     * answer; null cancels (`answer_question` without `values`). The question leaves the open
     * transcript once the host takes the answer or no longer holds it.
     */
    suspend fun answerQuestion(questionId: String, agentId: AgentId?, values: List<String>?): QuestionResult

    /**
     * Answers an MCP elicitation of [agentId] (`respond_elicitation`): only an accept carries
     * content. The card leaves the open transcript once the host takes the answer.
     */
    suspend fun respondElicitation(requestId: String, agentId: AgentId, reply: ElicitationReply): ElicitationResult

    /** Answers an agent that asks to install a connector (`answer_mcp_install`). */
    suspend fun answerInstall(card: InstallCard, answer: InstallAnswer): InstallAnswerResult =
        connectors?.requests?.answer(card, answer) ?: InstallAnswerResult.Failed(null, null)

    /**
     * [effort] is the agent's thought-level option id and the picked value. The host echoes the first
     * prompt under [turnId]. [cwd] is the worktree the chat runs in, null for the project's folder.
     * An agent that refuses [modeId] gets no prompt and no chat stays; [modePicked] is false for the
     * default the launcher shows, which only holds back an agent that starts in a looser mode.
     * [onCreated] runs once the chat is there and before its first prompt is on its way.
     */
    suspend fun newChat(
        project: Project?,
        entry: ComposerAgentEntry,
        draft: String,
        modelId: String?,
        blocks: PromptBlocks?,
        settings: List<Pair<String, JsonPrimitive>>,
        turnId: TurnId,
        cwd: String? = null,
        modeId: String? = null,
        modePicked: Boolean = true,
        onCreated: suspend (SessionId) -> Unit = {},
    ): NewChatResult

    /**
     * The model and options [chatId] last ran with, read from its history without opening it.
     * [controls] has them only for a chat this phone opened; null when the host kept none.
     */
    suspend fun storedControls(chatId: SessionId): SessionControls? = null

    /** The last [messages] messages of [chatId] without opening it; null when the computer has none to give. */
    suspend fun chatTail(chatId: SessionId, messages: Int): TranscriptModel? = null

    /** Which of [keys] are messages of [chatId] since [sinceMs]; null when the computer could not be asked. */
    suspend fun recorded(chatId: SessionId, keys: Set<String>, sinceMs: Long): Recorded? = null

    suspend fun reopen(chat: ChatSummary): ReopenResult

    suspend fun markRead(chatId: SessionId)

    /**
     * A model, a mode or an option for [chatId]. [controls] shows it at once. A chat without an agent
     * keeps it for the next one. A failure says why the agent did not take it. A model comes with the
     * [settings] it was last used with, as far as it still has them.
     */
    suspend fun pick(chatId: SessionId, pick: ControlPick, settings: List<ControlPick.Option> = emptyList()): ControlResult

    /** Stops one subagent of [chatId] by its record id (`stop_subagent`). */
    suspend fun stopSubagent(chatId: SessionId, agentId: AgentId, subagentId: String): SubagentStopResult

    /** `rename_session`: the chat's own title, shown at once and put back on a refusal. */
    suspend fun renameChat(chatId: SessionId, title: String): RenameResult

    /** `delete_session`: the chat leaves the host's history. */
    suspend fun deleteChat(chatId: SessionId): DeleteResult

    /** `close_session` on the chat's live agent; the chat stays in history. */
    suspend fun closeChat(chatId: SessionId): CloseResult

    /** `set_default_project`: where a device with no pick of its own starts. */
    suspend fun setDefaultProject(projectId: ProjectId): SetDefaultResult

    /** `update_project` with a new name, for every device. */
    suspend fun renameProject(projectId: ProjectId, name: String): RenameProjectResult

    /** The computer's bug report routes, over the same `http.invoke` as [files]. */
    val bugReports: BugReportApi

    /** The logins of Claude, Codex and Antigravity and how much of each is left; null in a fake that has none. */
    val accounts: AccountsRepository? get() = null

    /** The usage limit [chatId] stopped at, null while there is none. The chat has to be open. */
    fun limit(chatId: SessionId): Flow<ChatLimit?> = flowOf(null)

    /** Goes on with another account after a limit. */
    val accountMoves: AccountMoves? get() = null

    /** What this phone knows of [provider]'s accounts; [loadAccounts] reads them. */
    fun accountsOf(provider: AccountProvider): Flow<AccountsState> = accounts?.state(provider) ?: flowOf(AccountsState.Unsupported)

    /** The account [chatId]'s agent runs on, null when this phone does not know it. */
    fun accountOn(chatId: SessionId): Flow<AccountId?> = flowOf(null)

    suspend fun loadAccounts(provider: AccountProvider) {
        accounts?.load(provider)
    }

    /** The chats on their way to another account, and which one. */
    val movingChats: StateFlow<Map<SessionId, AccountId>> get() = accountMoves?.moving ?: NO_MOVES

    /** The chats that restart for new connectors. One of these cannot move, and one that moves cannot restart. */
    val restartingChats: StateFlow<Set<SessionId>> get() = connectors?.chats?.restarting ?: NO_RESTARTS

    /** Puts [chatId] on [to], one of the [ChatLimit.alternatives] of [limit], and has its agent go on. */
    suspend fun goOn(chatId: SessionId, limit: ChatLimit, to: AccountId): MoveResult =
        accountMoves?.goOn(chatId, limit, to) ?: MoveResult.Failed(null, started = false)

    /** Installs agents and signs them in; null in a fake that has none. */
    val agentSetup: AgentSetup? get() = null

    /** What agents may start themselves; null in a fake that has none. */
    val subagentSettings: SubagentSettingsRepository? get() = null

    /** Reads the agents of the computer again, after one was added there. */
    suspend fun refreshAgents() = Unit
}

private val NO_CATALOGS: StateFlow<Map<String, AgentCatalog>> = MutableStateFlow(emptyMap())
private val Known: StateFlow<Boolean> = MutableStateFlow(true)
private val Never: StateFlow<Boolean> = MutableStateFlow(false)
private val NO_MOVES: StateFlow<Map<SessionId, AccountId>> = MutableStateFlow(emptyMap())
private val NO_RESTARTS: StateFlow<Set<SessionId>> = MutableStateFlow(emptySet())

/** What `stop_subagent` answered. */
sealed interface SubagentStopResult {
    /** The agent was asked; it confirms by ending the record as cancelled. */
    data object Sent : SubagentStopResult

    data object AlreadyEnded : SubagentStopResult

    data class Failed(val message: String?) : SubagentStopResult
}

/** [HostWorkspace] over one W2 [HostDomain]. */
class DomainWorkspace(
    override val hostId: String,
    private val domain: HostDomain,
    private val link: HostLink,
) : HostWorkspace {
    override val projects: StateFlow<ProjectsState> get() = domain.projects.state
    override val chats: StateFlow<List<ChatSummary>> get() = domain.chats.chats
    override val chatsLoaded: StateFlow<Boolean> get() = domain.chats.loaded
    override val chatsLive: StateFlow<Boolean> get() = domain.chats.live
    override val chatsComplete: StateFlow<Boolean> get() = domain.chats.complete
    override val agentEntries: StateFlow<List<ComposerAgentEntry>> get() = domain.picker.entries
    override val agentsLoaded: StateFlow<Boolean> get() = domain.picker.loaded
    override val agentsUnread: StateFlow<Boolean> get() = domain.picker.unread
    private val http = WorkspaceHttp { link.request(WsMethods.HttpInvoke, it) }
    override val files: WorkspaceApi = HttpWorkspaceApi(http)
    override val bugReports: BugReportApi = BugReportApi(http)
    override val github: GithubApi = HttpGithubApi(http)
    override val linkPreviews: LinkPreviewApi = LinkPreviewApi(http)
    override val media: MediaApi = MediaApi(http)
    override val cardTools: CardToolsApi = CardToolsApi(http)
    override val connectors: HostConnectors get() = domain.connectors
    override val composerConnectors: ComposerConnectors by lazy { HostComposerConnectors(domain.connectors, domain.agents) }
    override val accounts: AccountsRepository get() = domain.accounts
    override val accountMoves: AccountMoves get() = domain.moves
    override val agentSetup: AgentSetup get() = domain.setup
    override val subagentSettings: SubagentSettingsRepository get() = domain.subagents

    override suspend fun refreshAgents() = domain.picker.refresh()

    override fun limit(chatId: SessionId): Flow<ChatLimit?> = domain.limits.of(chatId)
    override fun accountOn(chatId: SessionId): Flow<AccountId?> = domain.agents.accountOn(chatId)

    override val worktrees: WorktreeApi = WorktreeApi(http)
    override val agentCatalogs: StateFlow<Map<String, AgentCatalog>> get() = domain.catalogs.catalogs

    override suspend fun loadCatalog(configId: String) = domain.catalogs.load(configId)

    override suspend fun askAgent(project: Project, entry: ComposerAgentEntry, modelId: String?): AskResult = domain.asker.ask(project, entry, modelId)

    override fun keepAsking(open: Boolean) = domain.asker.keepOpen(open)

    override fun showKnown(chat: ChatSummary) = domain.showKnown(chat)

    override suspend fun askSettings(chat: ChatSummary, modelId: String): AskResult? {
        val entry = domain.picker.entryForConfig(chat.agentConfigId)?.takeIf { it.ready } ?: return null
        val project = projects.value.projects.firstOrNull { it.id == chat.projectId }?.takeIf { it.path != null } ?: return null
        return domain.asker.ask(project, entry, modelId).also {
            offerKnown(chat.id, entry.configId, modelId)
            showKnown(chat)
        }
    }

    private fun offerKnown(chatId: SessionId, configId: String, modelId: String) {
        agentCatalogs.value[configId]?.settingsOf(modelId)?.let { domain.picker.offer(chatId, modelId, it.options) }
    }

    override val cards: StateFlow<Boolean> get() = domain.settings.cards
    override val cardsKnown: StateFlow<Boolean> get() = domain.settings.loaded

    override suspend fun setCards(on: Boolean): Boolean = domain.settings.setCards(on)

    override val devices: DevicesApi get() = domain.devices

    override val chatDetails: StateFlow<Map<SessionId, ChatDetail>> get() = domain.chatDetails.details

    override fun changesIn(folder: String): StateFlow<GitDiffStat?> = domain.changes.of(folder)

    override fun projectIcon(project: ProjectId): StateFlow<ProjectIcon?> = domain.icons.of(project)

    override val noLayoutYet: StateFlow<Boolean> get() = domain.chats.noLayoutYet
    override val newerLayout: StateFlow<Boolean> get() = domain.chats.newerLayout

    override suspend fun setPinned(chatId: SessionId, pinned: Boolean): PlaceResult = domain.chats.setPinned(chatId, pinned)

    override suspend fun setArchived(chatId: SessionId, archived: Boolean): PlaceResult = domain.chats.setArchived(chatId, archived)

    override suspend fun markAllRead(chatIds: Collection<SessionId>): MarkAllReadResult = domain.chats.markAllRead(chatIds)

    override suspend fun answerPermissionAsk(ask: ChatAsk, option: PermissionOption?): ListAnswer = domain.answers.permission(ask, option)

    override suspend fun answerQuestionAsk(ask: ChatAsk, values: List<String>?): ListAnswer = domain.answers.question(ask, values)

    override fun selectProject(projectId: ProjectId?) = domain.projects.select(projectId)

    override suspend fun refresh() {
        domain.chats.refresh()
        domain.agents.refresh()
        domain.picker.refresh()
        domain.devices.refresh()
        domain.setup.endLeftovers()
    }

    override suspend fun openTranscript(chatId: SessionId, hostAway: Boolean): StateFlow<TranscriptModel> =
        domain.transcript.open(chatId, domain.agents.agentFor(chatId)?.id, hostAway)

    override fun closeTranscript(chatId: SessionId, keep: Boolean) = domain.transcript.close(chatId, keep)

    override suspend fun loadOlder(chatId: SessionId): OlderResult = domain.transcript.older(chatId)

    override fun prompt(chatId: SessionId): StateFlow<PromptState> = domain.actions.prompt(chatId)

    override fun controls(chatId: SessionId): StateFlow<SessionControls> = domain.picker.controlsFor(chatId)

    override fun agentFor(chatId: SessionId): AgentId? = domain.agents.agentFor(chatId)?.id

    override fun readyAgent(chatId: SessionId): AgentId? = domain.actions.readyAgent(chatId)

    override fun backgroundCommands(chatId: SessionId): HeldBackgroundCommands? = domain.agents.agentFor(chatId)?.backgroundIn(chatId)

    override fun submit(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks?, turnId: TurnId): SubmitResult =
        domain.switches.submit(chatId, agentId, text, blocks, turnId)

    override fun canSteer(chatId: SessionId): Flow<Boolean> =
        domain.agents.agents.map { agents -> agents.any { it.owns(chatId) && it.capabilities.canSteer } }.distinctUntilChanged()

    override fun steer(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks?, id: TurnId): SubmitResult? =
        domain.actions.steer(chatId, agentId, text, blocks, id)

    override fun steerQueued(chatId: SessionId, queuedId: String) = domain.actions.steerQueued(chatId, queuedId)

    override fun switchState(chatId: SessionId): StateFlow<SwitchState> = domain.switches.state(chatId)

    override val refusedSettings: SharedFlow<RefusedSetting> get() = domain.actions.refusedSettings

    override val switchOutcomes: SharedFlow<SwitchOutcome> get() = domain.switches.outcomes

    override fun armSwitch(chatId: SessionId, target: SwitchTarget, gate: SwitchGateInputs): SwitchBlock? =
        domain.switches.arm(chatId, target, gate)

    override fun cancelSwitch(chatId: SessionId) = domain.switches.cancel(chatId)

    override fun runSwitch(chatId: SessionId, draft: OutgoingPrompt, gate: SwitchGateInputs, turnId: TurnId) =
        domain.switches.send(chatId, draft, gate, turnId)

    override fun cancelQueued(chatId: SessionId, queuedId: String) = domain.actions.cancelQueued(chatId, queuedId)

    override fun moveQueued(chatId: SessionId, queuedId: String, toIndex: Int) = domain.actions.moveQueued(chatId, queuedId, toIndex)

    override suspend fun stop(chatId: SessionId): StopResult = domain.actions.stop(chatId)

    override suspend fun answerPermission(requestId: String, agentId: AgentId?, optionId: String?): PermissionResult =
        domain.actions.answerPermission(requestId, agentId, optionId)

    override suspend fun answerQuestion(questionId: String, agentId: AgentId?, values: List<String>?): QuestionResult =
        domain.actions.answerQuestion(questionId, agentId, values)

    override suspend fun respondElicitation(requestId: String, agentId: AgentId, reply: ElicitationReply): ElicitationResult =
        domain.actions.respondElicitation(requestId, agentId, reply)

    override suspend fun newChat(
        project: Project?,
        entry: ComposerAgentEntry,
        draft: String,
        modelId: String?,
        blocks: PromptBlocks?,
        settings: List<Pair<String, JsonPrimitive>>,
        turnId: TurnId,
        cwd: String?,
        modeId: String?,
        modePicked: Boolean,
        onCreated: suspend (SessionId) -> Unit,
    ): NewChatResult = domain.actions.newChat(
        project,
        entry,
        draft = draft,
        modelId = modelId,
        blocks = blocks,
        modeId = modeId,
        settings = settings,
        turnId = turnId,
        cwd = cwd,
        modePicked = modePicked,
        onCreated = onCreated,
    )

    // Not seeded into the picker: held controls win over a page, so a stale one would stick.
    override suspend fun storedControls(chatId: SessionId): SessionControls? =
        link.pageTail(chatId, limit = 1)?.let { SessionControls(models = it.models, modes = it.modes, configOptions = it.configOptions.orEmpty()) }

    override suspend fun chatTail(chatId: SessionId, messages: Int): TranscriptModel? =
        link.pageTail(chatId, limit = messages)?.let { withContext(Dispatchers.Default) { TranscriptFold.fromHistory(chatId, it) } }

    override suspend fun recorded(chatId: SessionId, keys: Set<String>, sinceMs: Long): Recorded? = link.recorded(chatId, keys, sinceMs)

    override suspend fun reopen(chat: ChatSummary): ReopenResult = domain.actions.openChat(chat)

    override suspend fun markRead(chatId: SessionId) {
        domain.chats.markRead(chatId)
    }

    override suspend fun pick(chatId: SessionId, pick: ControlPick, settings: List<ControlPick.Option>): ControlResult {
        val agent = domain.picker.entryForConfig(chats.value.firstOrNull { it.id == chatId }?.agentConfigId)
        if (pick is ControlPick.Model && agent != null) offerKnown(chatId, agent.configId, pick.id)
        return domain.actions.pick(chatId, pick, settings)
    }

    override suspend fun stopSubagent(chatId: SessionId, agentId: AgentId, subagentId: String): SubagentStopResult =
        when (val reply = link.request(WsMethods.StopSubagent, StopSubagentPayload(agentId, chatId, subagentId))) {
            is WsResult.Ok -> if (reply.value.outcome == "already_ended") SubagentStopResult.AlreadyEnded else SubagentStopResult.Sent
            is WsResult.Err -> SubagentStopResult.Failed(reply.error.message)
            is WsResult.Failed -> SubagentStopResult.Failed(null)
        }

    override suspend fun renameChat(chatId: SessionId, title: String): RenameResult = domain.actions.rename(chatId, title)

    override suspend fun deleteChat(chatId: SessionId): DeleteResult = domain.actions.delete(chatId)

    override suspend fun closeChat(chatId: SessionId): CloseResult = domain.actions.close(chatId)

    override suspend fun setDefaultProject(projectId: ProjectId): SetDefaultResult = domain.projects.setDefault(projectId)

    override suspend fun renameProject(projectId: ProjectId, name: String): RenameProjectResult =
        domain.projects.rename(projectId, name)

    fun close() = domain.close()
}
