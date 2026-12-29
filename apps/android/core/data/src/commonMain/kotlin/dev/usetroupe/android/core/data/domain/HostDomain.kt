package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.connectors.ConnectorsRepository
import dev.usetroupe.android.core.data.connectors.HostConnectors
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.data.session.SignInAgents
import dev.usetroupe.android.core.data.workspace.HttpWorkspaceApi
import dev.usetroupe.android.core.data.workspace.ProjectIconApi
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch

/**
 * Every domain repository for one host, wired together. Create one per [HostLink] (i.e. per
 * saved host with a live connection) and hand its pieces to the UI:
 *
 * - [projects] and [chats] fill the drawer; [chats] serves every project, so switching the
 *   active project never touches the connection.
 * - [picker] fills the new-chat launcher and each chat's composer controls.
 * - [transcript] opens a chat (cache, tail, live stream) and publishes [TranscriptRepository.liveEvents]
 *   and [TranscriptRepository.turnEnds].
 * - [actions] mutates: new chat, send and queue, stop, permission and question answers, reopen,
 *   and a chat's rename, delete and close, which show in [chats] at once.
 * - [catalogs] is what each agent offers before it has a chat, and [asker] asks it.
 * - [chatDetails], [changes] and [answers] are for a chat list: what each chat asks and does, a
 *   project's uncommitted changes, and answering without opening the chat. Pins and the archive are in [chats].
 * - [settings] is what the app settings of every device say on this host.
 * - [devices] is who may open this host.
 * - `snapshots` keeps the chat list on this phone ([HostSnapshot]), so it is there before the host answers.
 * - [connectors] are the MCP servers of this host: the list, the catalog, installs and sign-ins.
 *   [actions] and [switches] start chats with the ones that are on.
 * - [switches] moves a running chat to another agent; [handoff] builds what the new agent reads.
 * - [accounts] has the logins of each provider and how much of them is left, [limits] says when a
 *   chat ran out, and [moves] goes on with another account.
 * - [setup] installs agents and signs them in, [subagents] says what agents may start themselves.
 * - [icons] has the icon of each project, for the lists that name projects.
 *
 * The wiring that is not obvious: the picker's per-chat controls are fed by the transcript's live
 * events, resets and history pages (they are not in `SessionControls`' own stream), the prompt queue is
 * released by the transcript's turn ends, an answered question leaves the transcript through the
 * actions, an open chat stops working when the chat list's activity watch says so, the agents are
 * read again when a chat starts to work (the host does not say when an agent gets a chat), and the
 * connector list is read again when the agent of an open chat installed one. Doing that here keeps
 * the classes independently testable.
 */
class HostDomain(
    link: HostLink,
    private val scope: CoroutineScope,
    hostId: String,
    cache: TranscriptCache? = null,
    pageSize: Int = TranscriptRepository.DEFAULT_PAGE_SIZE,
    clock: () -> Long = ::epochMillis,
    idFactory: () -> String = ::randomUuid,
    handoff: HandoffBuilder = HandoffBuilder.DraftOnly,
    snapshots: HostSnapshots? = null,
    keptIcons: ProjectIconStore? = null,
    signIns: SignInAgents = SignInAgents(),
    /** This phone's id on the host, once signed in. */
    deviceId: () -> String? = { null },
    /** Where the transcript folds pages; a test keeps it on its own thread. */
    compute: CoroutineContext = Dispatchers.Default,
) {
    val projects: ProjectsRepository = ProjectsRepository(link, scope)

    /** First, so the archive is known before the chats arrive. */
    private val places: SidebarLayoutRepository = SidebarLayoutRepository(link, scope, idFactory)

    val chats: ChatsRepository = ChatsRepository(link, scope, places, clock)

    val chatDetails: ChatDetailsRepository = ChatDetailsRepository(link, scope)

    val changes: ProjectChangesRepository =
        ProjectChangesRepository(chats, scope, HttpWorkspaceApi(WorkspaceHttp { link.request(WsMethods.HttpInvoke, it) })::diffStat)

    val icons: ProjectIconsRepository =
        ProjectIconsRepository(link, projects.state, scope, hostId, keptIcons, clock, ProjectIconApi(WorkspaceHttp { link.request(WsMethods.HttpInvoke, it) })::find)

    val agents: AgentsRepository = AgentsRepository(link, scope)

    val picker: PickerRepository = PickerRepository(link, scope, onModelSettings = ::learn)

    val catalogs: AgentCatalogs = AgentCatalogs(link, deviceId, clock)

    val settings: AppSettingsRepository = AppSettingsRepository(link, scope)

    val devices: DevicesRepository = DevicesRepository(link, scope)

    val transcript: TranscriptRepository =
        TranscriptRepository(
            link, hostId, scope, cache, clock, pageSize, compute,
            onHistoryPage = picker::seedFromHistory,
            onReset = { chat, events ->
                picker.restarted(chat, events)
                // Those are only the end of the log and need not name the mode. A page always does.
                scope.launch { link.pageTail(chat, limit = 1)?.let { picker.seedFromHistory(chat, agentId = null, page = it) } }
            },
        )

    private val connectorList = ConnectorsRepository(link, scope, idFactory)

    val actions: ChatActions = ChatActions(
        link = link,
        agents = agents,
        picker = picker,
        scope = scope,
        clock = clock,
        idFactory = idFactory,
        turnEnds = transcript.turnEnds,
        // Not the rows of [chats]: those are a moment behind, and what is queued in that moment would miss the end below.
        hostBusy = { chatId -> chatId.value in chats.busyChats.value.orEmpty() },
        steerLanded = { chatId, steerId ->
            val key = TranscriptFold.steerKey(steerId)
            if (transcript.shows(chatId, key)) Recorded(setOf(key)) else link.recorded(chatId, setOf(key), sinceMs = clock() - LOOK_BACK_MS)
        },
        chats = chats,
        onPermissionSettled = transcript::settlePermission,
        onQuestionSettled = transcript::settleQuestion,
        onElicitationSettled = transcript::settleElicitation,
        connectors = connectorList,
        onAgentControls = catalogs::keep,
    )

    val asker: ModelAsker = ModelAsker(link, actions, catalogs, scope)

    val connectors: HostConnectors = HostConnectors(link, scope, connectorList, agents, picker, actions, transcript::settleInstall)

    val answers: ListAnswers = ListAnswers(actions)

    val switches: AgentSwitches = AgentSwitches(
        link = link,
        agents = agents,
        picker = picker,
        actions = actions,
        chats = chats,
        transcripts = transcript,
        scope = scope,
        handoff = handoff,
        idFactory = idFactory,
        connectors = connectorList,
    )

    val accounts: AccountsRepository = AccountsRepository(link, agents, picker, clock, idFactory)

    val limits: ChatLimits = ChatLimits(transcript, chats, agents, accounts, scope, clock)

    val setup: AgentSetup = AgentSetup(link, hostId, picker, accounts, agents, signIns, scope, clock, idFactory)

    val subagents: SubagentSettingsRepository = SubagentSettingsRepository(link)

    val moves: AccountMoves = AccountMoves(link, accounts, agents, chats, transcript, actions, limits, scope, idFactory)

    init {
        scope.launch {
            transcript.liveEvents.collect { event ->
                // Another device can have moved the chat. Then the agent this phone opened it on may keep a copy.
                (event.event as? SessionEvent.UserPrompt)?.let { agents.opened(event.chatId, it.agentId) }
                picker.apply(event.event, event.seq)
            }
        }
        scope.launch {
            transcript.liveEvents.filter { it.event is SessionEvent.ConnectorsChanged }.conflate().collect { connectorList.refresh() }
        }
        scope.launch { chats.busyChats.collect(transcript::onHostActivity) }
        scope.launch {
            var working = emptySet<String>()
            chats.busyChats.filterNotNull().collect { busy ->
                (working - busy).forEach { actions.idle(SessionId(it)) }
                working = busy
            }
        }
        scope.launch { chats.workStarts.filter { it > 0 }.collect { agents.refresh() } }
        if (snapshots != null) scope.launch { keepList(hostId, snapshots) }
    }

    /**
     * A chat that rests, and whose history says nothing its model can be set to, shows what the phone knows of
     * that model. When the history says that there is nothing, only what was heard since the chat last ran counts.
     */
    fun showKnown(chat: ChatSummary) {
        if (agents.agentFor(chat.id) != null) return
        val had = picker.reported(chat.id)
        val model = had.currentModelId?.takeIf { had.modelSettings.isEmpty() } ?: return
        val config = picker.entryForConfig(chat.agentConfigId)?.configId ?: chat.agentConfigId ?: return
        val known = catalogs.catalogs.value[config]?.settingsOf(model)?.takeIf { it.at > if (had.settingsUnknown) 0L else chat.updatedAt } ?: return
        picker.rests(chat.id, model, known.options)
    }

    private fun learn(chatId: SessionId, modelId: String, options: List<SessionConfigOption>) {
        val config = agents.agentFor(chatId)?.configId ?: return
        scope.launch { catalogs.learn(picker.entryForConfig(config)?.configId ?: config, modelId, options) }
    }

    private suspend fun keepList(hostId: String, snapshots: HostSnapshots) {
        snapshots.load(hostId)?.let { kept ->
            places.seed(kept.layout)
            projects.seed(kept.projects)
            chats.seed(kept.sessions)
        }
        combine(chats.index, projects.list, places.layout) { sessions, list, layout ->
            if (sessions == null || list == null) null else HostSnapshot(sessions, list, layout)
        }
            .filterNotNull()
            .distinctUntilChanged()
            .conflate()
            .collect {
                snapshots.save(hostId, it)
                delay(HostSnapshots.SAVE_EVERY_MS)
            }
    }

    /** Releases every open chat stream; the caller closes the connection itself. */
    fun close() {
        for (chatId in transcript.openChats()) {
            transcript.close(SessionId(chatId))
        }
    }
}
