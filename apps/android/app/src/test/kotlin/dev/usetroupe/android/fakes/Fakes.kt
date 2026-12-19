package dev.usetroupe.android.fakes

import dev.usetroupe.android.connect.SignInPort
import dev.usetroupe.android.connect.SignInState
import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.ControlResult
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.OlderResult
import dev.usetroupe.android.core.data.domain.PermissionResult
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.StopResult
import dev.usetroupe.android.core.data.domain.StoredAgentConfig
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import dev.usetroupe.android.hosts.Account
import dev.usetroupe.android.hosts.FleetSnapshot
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.hosts.OpenHostResult
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.serialization.json.JsonPrimitive

/** Fixed data the ViewModel and screenshot tests share. */
object Fixtures {
    const val NOW = 1_766_000_000_000L
    const val HOST_A = "host-a"
    const val HOST_B = "host-b"

    fun host(id: String, name: String, archived: Boolean = false, relay: Boolean = true) = SavedHost(
        hostId = id,
        name = name,
        pinnedPublicSpki = "spki-$id",
        fingerprint = "fp-$id",
        e2eeOnly = false,
        routes = listOf(
            if (relay) {
                StoredRoute("https://connect.usetroupe.dev/relay/$id", ConnectRouteKind.RELAY)
            } else {
                StoredRoute("https://$id.example.com", ConnectRouteKind.CUSTOM)
            },
        ),
        lastRouteByNetwork = emptyMap(),
        addedAt = NOW - 86_400_000,
        lastSeenAt = NOW - 120_000,
        archived = archived,
    )

    val projects = ProjectsState(
        projects = listOf(
            Project(ProjectId("p-web"), "troupe-web", color = "blue", path = "/src/troupe-web"),
            Project(ProjectId("p-api"), "billing-api", color = "green", path = "/src/billing-api"),
        ),
        activeProjectId = ProjectId("p-web"),
        loaded = true,
    )

    fun chat(id: String, title: String, project: String? = "p-web", busy: Boolean = false, unread: Boolean = false, ageMs: Long = 60_000) =
        ChatSummary(
            id = SessionId(id),
            projectId = project?.let(::ProjectId),
            title = title,
            createdAt = NOW - ageMs - 1_000,
            updatedAt = NOW - ageMs,
            cwd = "/src/troupe-web",
            status = PersistedSessionStatus.Active,
            busy = busy,
            unread = unread,
            quick = project == null,
            stableAgentNamespace = "config:acp-registry:claude-acp",
        )

    val chats = listOf(
        chat("c1", "Fix the flaky login test", busy = true),
        chat("c2", "Add dark mode to settings", ageMs = 3_600_000),
        chat("c3", "Billing webhook retries", project = "p-api", ageMs = 7_200_000),
        chat("c4", "Quick question about regex", project = null, ageMs = 600_000),
    )

    val claude = ComposerAgentEntry(
        id = "claude-acp",
        configId = "acp-registry:claude-acp",
        name = "Claude Code",
        config = StoredAgentConfig(id = "acp-registry:claude-acp", name = "Claude Code", command = "npx"),
        status = AgentStatus.Ready,
    )

    val codex = ComposerAgentEntry(
        id = "codex-acp",
        configId = "acp-registry:codex-acp",
        name = "Codex",
        status = AgentStatus.InstallRequired,
        installable = true,
    )

    fun transcript(chatId: String) = TranscriptModel(
        chatId = SessionId(chatId),
        agentId = AgentId("agent-1"),
        title = "Fix the flaky login test",
        items = listOf(
            TranscriptItem.UserMessage(
                key = "turn:t1",
                seq = 1,
                turnId = TurnId("t1"),
                blocks = listOf(ContentBlock.Text("The login test fails one run in five. Can you find out why?")),
                text = "The login test fails one run in five. Can you find out why?",
            ),
            TranscriptItem.AssistantText(
                key = "m1",
                seq = 2,
                messageId = "m1",
                text = "The test waits for the redirect with a fixed 500 ms sleep. On a slow run the session cookie lands later, so the assertion reads the old page. I will replace the sleep with a wait on the URL.",
                streaming = false,
            ),
        ),
    )
}

class FakeHostsPort(
    saved: List<SavedHost>? = emptyList(),
    signedIn: Boolean = false,
) : HostsPort {
    override val hosts = MutableStateFlow(saved)
    override val fleet = MutableStateFlow(FleetSnapshot())
    override val account = MutableStateFlow(Account(signedIn = signedIn, login = if (signedIn) "octo" else null))

    val opened = mutableListOf<String>()
    val paired = mutableListOf<AddHostInput.PairingLink>()
    var openResult: OpenHostResult = OpenHostResult.Started

    override suspend fun refreshFleet() = Unit

    override suspend fun open(hostId: String): OpenHostResult {
        opened += hostId
        return openResult
    }

    override suspend fun pair(link: AddHostInput.PairingLink): OpenHostResult {
        paired += link
        return openResult
    }

    override suspend fun pairWithCode(address: String, code: String): OpenHostResult = openResult

    override suspend fun openAddress(url: String): OpenHostResult = openResult

    override suspend fun rename(hostId: String, name: String): Boolean {
        hosts.value = hosts.value?.map { if (it.hostId == hostId) it.copy(name = name) else it }
        return true
    }

    override suspend fun setArchived(hostId: String, archived: Boolean): Boolean {
        hosts.value = hosts.value?.map { if (it.hostId == hostId) it.copy(archived = archived) else it }
        return true
    }

    override suspend fun remove(hostId: String): Boolean {
        hosts.value = hosts.value?.filterNot { it.hostId == hostId }
        return true
    }

    override suspend fun signOut() {
        account.value = Account(signedIn = false)
    }
}

class FakeSignIn : SignInPort {
    override val state = MutableStateFlow<SignInState>(SignInState.Idle)
    var starts = 0
    var polls = 0

    override fun start() {
        starts++
        state.value = SignInState.Waiting("https://connect.usetroupe.dev/auth/start")
    }

    override fun reopenBrowser() = Unit

    override fun pollNow() {
        polls++
    }

    override fun cancel() {
        state.value = SignInState.Idle
    }

    override fun reset() {
        state.value = SignInState.Idle
    }
}

class FakeSessions(workspace: HostWorkspace? = null, link: LinkState = LinkState.Connected(write = true)) : SessionPort {
    override val links = MutableStateFlow(if (workspace != null) mapOf(workspace.hostId to link) else emptyMap())
    override val activeHostId = MutableStateFlow(workspace?.hostId)
    override val workspace = MutableStateFlow(workspace)
    val visible = mutableListOf<Pair<String, List<SessionId>>>()

    fun setLink(link: LinkState) {
        val id = activeHostId.value ?: return
        links.value = links.value + (id to link)
    }

    override fun setVisibleChats(hostId: String, chatIds: List<SessionId>) {
        visible += hostId to chatIds
    }
}

class FakeWorkspace(
    override val hostId: String = Fixtures.HOST_A,
    projects: ProjectsState = Fixtures.projects,
    chats: List<ChatSummary> = Fixtures.chats,
    entries: List<ComposerAgentEntry> = listOf(Fixtures.claude, Fixtures.codex),
) : HostWorkspace {
    override val projects = MutableStateFlow(projects)
    override val chats = MutableStateFlow(chats)
    override val agentEntries = MutableStateFlow(entries)

    private val transcripts = mutableMapOf<String, MutableStateFlow<TranscriptModel>>()
    private val prompts = mutableMapOf<String, MutableStateFlow<PromptState>>()
    private val agents = mutableMapOf<String, AgentId>()

    val selected = mutableListOf<ProjectId?>()
    val submitted = mutableListOf<Triple<String, AgentId, String>>()
    val newChats = mutableListOf<Pair<Project?, String>>()
    val stops = mutableListOf<String>()
    val answers = mutableListOf<Pair<String, String?>>()
    val read = mutableListOf<String>()
    var refreshes = 0
    var newChatResult: NewChatResult = NewChatResult.Started(SessionId("c-new"), AgentId("agent-new"), cwd = null, prompt = null)

    fun live(chatId: String, agent: String = "agent-1") {
        agents[chatId] = AgentId(agent)
    }

    fun transcriptOf(chatId: String) = transcripts.getOrPut(chatId) { MutableStateFlow(Fixtures.transcript(chatId)) }

    override fun selectProject(projectId: ProjectId?) {
        selected += projectId
        projects.value = projects.value.copy(activeProjectId = projectId)
    }

    override suspend fun refresh() {
        refreshes++
    }

    override suspend fun openTranscript(chatId: SessionId): StateFlow<TranscriptModel> = transcriptOf(chatId.value)

    override fun closeTranscript(chatId: SessionId) = Unit

    override suspend fun loadOlder(chatId: SessionId): OlderResult = OlderResult.NoMore

    override fun prompt(chatId: SessionId): StateFlow<PromptState> = prompts.getOrPut(chatId.value) { MutableStateFlow(PromptState()) }

    override fun controls(chatId: SessionId): StateFlow<SessionControls> = MutableStateFlow(SessionControls())

    override fun agentFor(chatId: SessionId): AgentId? = agents[chatId.value]

    override fun submit(chatId: SessionId, agentId: AgentId, text: String): SubmitResult {
        submitted += Triple(chatId.value, agentId, text)
        return SubmitResult.Sent(TurnId("t-${submitted.size}"))
    }

    override fun cancelQueued(chatId: SessionId, queuedId: String) = Unit

    override suspend fun stop(chatId: SessionId): StopResult {
        stops += chatId.value
        return StopResult.Stopped
    }

    override suspend fun answerPermission(requestId: String, agentId: AgentId?, optionId: String?): PermissionResult {
        answers += requestId to optionId
        return PermissionResult.Answered
    }

    override suspend fun newChat(project: Project?, entry: ComposerAgentEntry, draft: String, modelId: String?): NewChatResult {
        newChats += project to draft
        return newChatResult
    }

    override suspend fun reopen(chat: ChatSummary): ReopenResult {
        val agent = AgentId("agent-reopened")
        agents[chat.id.value] = agent
        return ReopenResult.AlreadyLive(agent)
    }

    override suspend fun markRead(chatId: SessionId) {
        read += chatId.value
    }

    override suspend fun setModel(chatId: SessionId, agentId: AgentId, modelId: String): ControlResult = ControlResult.Ok

    override suspend fun setMode(chatId: SessionId, agentId: AgentId, modeId: String): ControlResult = ControlResult.Ok

    override suspend fun setOption(chatId: SessionId, agentId: AgentId, optionId: String, value: JsonPrimitive): ControlResult = ControlResult.Ok
}
