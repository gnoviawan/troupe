package dev.usetroupe.android.fakes

import dev.usetroupe.android.connect.SignInPort
import dev.usetroupe.android.connect.SignInState
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.connectors.HostConnectors
import dev.usetroupe.android.core.data.connectors.InstallAnswer
import dev.usetroupe.android.core.data.connectors.InstallAnswerResult
import dev.usetroupe.android.core.data.domain.AccountsRepository
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.ChatLimit
import dev.usetroupe.android.core.data.domain.MoveResult
import dev.usetroupe.android.core.data.domain.Recorded
import dev.usetroupe.android.core.data.domain.RefusedSetting
import dev.usetroupe.android.core.data.domain.SteerStage
import dev.usetroupe.android.core.data.domain.SwitchAttempt
import dev.usetroupe.android.core.data.domain.SwitchStep
import dev.usetroupe.android.core.data.workspace.WorktreeApi
import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.AskResult
import dev.usetroupe.android.core.data.domain.ListAnswer
import dev.usetroupe.android.core.data.domain.MarkAllReadResult
import dev.usetroupe.android.core.data.domain.PlaceResult
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.SwitchBlock
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.data.domain.switchGate
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.PermissionOption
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
import dev.usetroupe.android.core.data.domain.HostSnapshot
import dev.usetroupe.android.core.data.domain.HostSnapshots
import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.OlderResult
import dev.usetroupe.android.core.data.domain.PermissionResult
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectIcon
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.PromptBlocks
import dev.usetroupe.android.core.data.domain.PromptRoute
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionResult
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.core.data.domain.RenameResult
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.data.domain.SteeringPrompt
import dev.usetroupe.android.core.data.domain.StopResult
import dev.usetroupe.android.core.data.domain.StoredAgentConfig
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.modelSettings
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.workspace.BugReportApi
import dev.usetroupe.android.core.data.workspace.MediaApi
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ConfigOptionCategory
import dev.usetroupe.android.core.model.ConfigSelectEntry
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.PlanEntry
import dev.usetroupe.android.core.model.PlanEntryPriority
import dev.usetroupe.android.core.model.PlanEntryStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionMode
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SessionModel
import dev.usetroupe.android.core.model.SessionModelState
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import dev.usetroupe.android.hosts.Account
import dev.usetroupe.android.hosts.FleetSnapshot
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.hosts.OpenHostResult
import dev.usetroupe.android.session.ComposerConnectors
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import dev.usetroupe.android.session.SubagentStopResult
import dev.usetroupe.android.ui.followLink
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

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
        live = true,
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
        stored = true,
    )

    /** A session on Sonnet with High effort and Bypass permissions, as a chat's history page carries it. */
    val controls = SessionControls(
        models = SessionModelState("sonnet", listOf(SessionModel("sonnet", "Sonnet 5.5"), SessionModel("opus", "Opus 5.5"))),
        modes = SessionModeState("bypassPermissions", listOf(SessionMode("default", "Ask first"), SessionMode("bypassPermissions", "Bypass permissions"))),
        configOptions = listOf(
            SessionConfigOption(
                id = "thought_level",
                name = "Thinking",
                category = ConfigOptionCategory("thought_level"),
                type = SessionConfigOption.TYPE_SELECT,
                currentValue = JsonPrimitive("high"),
                options = listOf(ConfigSelectEntry.Option("low", "Low"), ConfigSelectEntry.Option("high", "High")),
            ),
        ),
    )

    /** A second Ready agent, for switching a chat. */
    val gemini = ComposerAgentEntry(
        id = "gemini-cli",
        configId = "acp-registry:gemini-cli",
        name = "Gemini CLI",
        config = StoredAgentConfig(id = "acp-registry:gemini-cli", name = "Gemini CLI", command = "npx"),
        status = AgentStatus.Ready,
        stored = true,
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

/** A finished turn with real work: a thought, a read, a search, a subagent, two edits, a test run and a plan. */
object WorkFixtures {
    const val CHAT = "c2"
    const val CWD = "/src/troupe-web"
    const val DISPATCH = "termul-subagent:sess-c2-sub-a"
    const val SUBAGENT_ID = "sess-c2-sub-a"
    const val SETTINGS = "$CWD/src/settings/settings-page.tsx"
    const val THEME_CHOICE = "$CWD/src/settings/use-theme-choice.ts"

    fun input(vararg pairs: Pair<String, String>): JsonObject = buildJsonObject { pairs.forEach { (k, v) -> put(k, v) } }

    /** `_meta["termul/subagent"]` as the host writes it (`ws-event.json` `tool_call_update`). */
    fun subagentMeta(
        activity: String = "idle",
        reason: String? = "completed",
        startedAt: Long = Fixtures.NOW - 120_000,
        endedAt: Long? = Fixtures.NOW - 72_000,
        title: String = "Check theme contrast",
        id: String = SUBAGENT_ID,
        dispatch: String = DISPATCH,
    ): JsonElement = buildJsonObject {
        putJsonObject("termul/subagent") {
            put("id", id)
            put("rootSessionId", "sess-$CHAT")
            put("dispatchToolCallId", dispatch)
            put("source", "acp-rfd")
            put("title", title)
            put("description", "general-purpose")
            put("background", false)
            put("activity", activity)
            if (reason != null) putJsonObject("end") { put("reason", reason) }
            put("startedAt", startedAt)
            if (endedAt != null) put("endedAt", endedAt)
            putJsonObject("caps") {
                put("stop", "session-cancel")
                put("transcript", "live")
                put("liveProgress", true)
                put("usage", true)
            }
        }
    }

    private const val OLD_SETTINGS = "export function SettingsPage() {\n  return <Section title=\"Appearance\" />\n}\n"
    private const val NEW_SETTINGS =
        "export function SettingsPage() {\n  const [dark, setDark] = useThemeChoice()\n  return (\n    <Section title=\"Appearance\">\n      <Switch label=\"Dark mode\" checked={dark} onChange={setDark} />\n    </Section>\n  )\n}\n"
    private const val THEME_HOOK =
        "const KEY = 'troupe.theme'\n\nexport function useThemeChoice() {\n  const [dark, setDark] = useState(() => localStorage.getItem(KEY) === 'dark')\n  useEffect(() => localStorage.setItem(KEY, dark ? 'dark' : 'light'), [dark])\n  return [dark, setDark] as const\n}\n"

    val items: List<TranscriptItem> = listOf(
        TranscriptItem.UserMessage(
            key = "turn:t2",
            seq = 1,
            turnId = TurnId("t2"),
            blocks = listOf(ContentBlock.Text("Add a dark mode switch to the settings page, and keep the choice after a reload.")),
            text = "Add a dark mode switch to the settings page, and keep the choice after a reload.",
        ),
        TranscriptItem.Thought(
            key = "msg:thought:th1",
            seq = 2,
            messageId = "th1",
            text = "The settings page reads its theme from **useTheme**. The choice has to live in local storage so a reload keeps it.",
            streaming = false,
        ),
        TranscriptItem.ToolCall(
            key = "tool:read-1",
            seq = 3,
            toolCallId = "read-1",
            title = "Read settings-page.tsx",
            kind = ToolKind.Read,
            status = ToolCallStatus.Completed,
            locations = listOf(ToolCallLocation(SETTINGS)),
            rawInput = input("file_path" to SETTINGS),
        ),
        TranscriptItem.ToolCall(
            key = "tool:search-1",
            seq = 4,
            toolCallId = "search-1",
            title = "grep useTheme",
            kind = ToolKind.Search,
            status = ToolCallStatus.Completed,
            rawInput = input("pattern" to "useTheme"),
        ),
        TranscriptItem.ToolCall(
            key = "tool:$DISPATCH",
            seq = 5,
            toolCallId = DISPATCH,
            title = "Check theme contrast",
            kind = ToolKind.Other,
            status = ToolCallStatus.Completed,
            subagentText = "Checked 14 colour tokens against the dark palette.\nAll text passes AA contrast.",
            meta = subagentMeta(),
        ),
        TranscriptItem.ToolCall(
            key = "tool:edit-1",
            seq = 6,
            toolCallId = "edit-1",
            title = "Edit settings-page.tsx",
            kind = ToolKind.Edit,
            status = ToolCallStatus.Completed,
            locations = listOf(ToolCallLocation(SETTINGS)),
            content = listOf(ToolCallContent.Diff(SETTINGS, OLD_SETTINGS, NEW_SETTINGS)),
        ),
        TranscriptItem.ToolCall(
            key = "tool:edit-2",
            seq = 7,
            toolCallId = "edit-2",
            title = "Write use-theme-choice.ts",
            kind = ToolKind.Edit,
            status = ToolCallStatus.Completed,
            content = listOf(ToolCallContent.Diff(THEME_CHOICE, null, THEME_HOOK)),
        ),
        TranscriptItem.ToolCall(
            key = "tool:run-1",
            seq = 8,
            toolCallId = "run-1",
            title = "bun test src/settings",
            kind = ToolKind.Execute,
            status = ToolCallStatus.Completed,
            rawInput = input("command" to "bun test src/settings"),
            content = listOf(ToolCallContent.Content(ContentBlock.Text("bun test v1.3.4\n\n 6 pass\n 0 fail\nRan 6 tests across 2 files."))),
        ),
        TranscriptItem.AssistantText(
            key = "msg:agent:m2",
            seq = 9,
            messageId = "m2",
            text = "Settings now has a **Dark mode** switch. The choice is saved in local storage, so a reload keeps it, and the six settings tests pass.",
            streaming = false,
        ),
        TranscriptItem.Plan(
            seq = 10,
            entries = listOf(
                PlanEntry("Add the dark mode switch", PlanEntryPriority.High, PlanEntryStatus.Completed),
                PlanEntry("Save the choice in local storage", PlanEntryPriority.Medium, PlanEntryStatus.Completed),
                PlanEntry("Check contrast in the dark palette", PlanEntryPriority.Low, PlanEntryStatus.Completed),
                PlanEntry("Add a test for the reload", PlanEntryPriority.Medium, PlanEntryStatus.Pending),
            ),
        ),
    )

    fun transcript(chatId: String = CHAT) = TranscriptModel(
        chatId = SessionId(chatId),
        agentId = AgentId("agent-1"),
        title = "Add dark mode to settings",
        items = items,
        completedTurns = setOf(TurnId("t2")),
        hasOlder = false,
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

    /** Runs while a computer is opened, as the grant request does. */
    var opening: suspend (hostId: String) -> Unit = {}

    override suspend fun refreshFleet() = Unit

    override suspend fun open(hostId: String): OpenHostResult {
        opened += hostId
        opening(hostId)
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

    /** Computers this phone was removed on. */
    val left = mutableListOf<String>()

    override suspend fun leave(hostId: String) {
        left += hostId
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

/** A phone that keeps no chat list. */
object NoSnapshots : HostSnapshots {
    override suspend fun load(hostId: String): HostSnapshot? = null

    override suspend fun save(hostId: String, snapshot: HostSnapshot) = Unit
}

class FakeSessions(workspace: HostWorkspace? = null, link: LinkState = LinkState.Connected(write = true)) : SessionPort {
    override val links = MutableStateFlow(if (workspace != null) mapOf(workspace.hostId to link) else emptyMap())
    override val activeHostId = MutableStateFlow(workspace?.hostId)
    override val shownLink = followLink(links, activeHostId, onScreen = flowOf(true)) { Fixtures.NOW }
    override val workspace = MutableStateFlow(workspace)
    val visible = mutableListOf<Pair<String, List<SessionId>>>()

    fun setLink(link: LinkState) {
        val id = activeHostId.value ?: return
        links.value = links.value + (id to link)
    }

    override fun setVisibleChats(hostId: String, chatIds: List<SessionId>) {
        visible += hostId to chatIds
    }

    override val deviceChanges = MutableStateFlow<Map<String, DeviceChangesBannerUi>>(emptyMap())
    val asks = mutableListOf<String>()
    val approvalsAcknowledged = mutableListOf<String>()

    /** Puts the shown host's request to make changes in [state]. */
    fun setDeviceChanges(state: DeviceChangesBannerUi) {
        val id = activeHostId.value ?: return
        deviceChanges.value = deviceChanges.value + (id to state)
    }

    override fun askToMakeChanges(hostId: String) {
        asks += hostId
    }

    override fun acknowledgeChangesApproved(hostId: String) {
        approvalsAcknowledged += hostId
    }
}

class FakeWorkspace(
    override val hostId: String = Fixtures.HOST_A,
    projects: ProjectsState = Fixtures.projects,
    chats: List<ChatSummary> = Fixtures.chats,
    entries: List<ComposerAgentEntry> = listOf(Fixtures.claude, Fixtures.codex),
    override val files: FakeWorkspaceApi = FakeWorkspaceApi(),
    override val github: FakeGithubApi = FakeGithubApi(),
) : HostWorkspace {
    override val projects = MutableStateFlow(projects)
    override val chats = MutableStateFlow(chats)
    override val chatsLoaded = MutableStateFlow(true)

    /** False: [chats] is what the phone kept, and the computer has not answered yet. */
    override val chatsLive = MutableStateFlow(true)

    /** False: the computer could not open its chats, and its list is empty. */
    override val chatsComplete = MutableStateFlow(true)
    override val agentEntries = MutableStateFlow(entries)
    override val agentsLoaded = MutableStateFlow(true)
    override val agentsUnread = MutableStateFlow(false)
    var agentRefreshes = 0

    /** Set to have the computer send its agents only when it completes. */
    var agentReads: CompletableDeferred<Unit>? = null

    override suspend fun refreshAgents() {
        agentRefreshes++
        agentReads?.await()
    }

    override val cards = MutableStateFlow(false)
    override var composerConnectors: ComposerConnectors? = null
    override var connectors: HostConnectors? = null
    override var devices: DevicesApi? = null
    override var media: MediaApi? = null
    override var accounts: AccountsRepository? = null
    override val cardsKnown = MutableStateFlow(true)

    /** Set to have the computer refuse the cards setting. */
    var refusesCards = false

    override suspend fun setCards(on: Boolean): Boolean = !refusesCards.also { if (!it) cards.value = on }

    override val chatDetails = MutableStateFlow<Map<SessionId, ChatDetail>>(emptyMap())

    /** The uncommitted changes of each folder. */
    val changes = mutableMapOf<String, MutableStateFlow<GitDiffStat?>>()
    override fun changesIn(folder: String): StateFlow<GitDiffStat?> = changes.getOrPut(folder) { MutableStateFlow(null) }

    /** By project id. */
    val icons = mutableMapOf<String, MutableStateFlow<ProjectIcon?>>()
    override fun projectIcon(project: ProjectId): StateFlow<ProjectIcon?> = icons.getOrPut(project.value) { MutableStateFlow(null) }

    override val noLayoutYet = MutableStateFlow(false)
    override val newerLayout = MutableStateFlow(false)
    override val movingChats = MutableStateFlow<Map<SessionId, AccountId>>(emptyMap())
    override val restartingChats = MutableStateFlow<Set<SessionId>>(emptySet())

    /** `setPinned` and `setArchived` calls, and what the computer says to them. */
    val pins = mutableListOf<Pair<String, Boolean>>()
    val archives = mutableListOf<Pair<String, Boolean>>()
    var placeResult: PlaceResult = PlaceResult.Saved
    var archiveGate: CompletableDeferred<Unit>? = null

    override suspend fun setPinned(chatId: SessionId, pinned: Boolean): PlaceResult {
        pins += chatId.value to pinned
        if (placeResult == PlaceResult.Saved) place(chatId) { it.copy(pinKey = if (pinned) "V" else null) }
        return placeResult
    }

    override suspend fun setArchived(chatId: SessionId, archived: Boolean): PlaceResult {
        archives += chatId.value to archived
        archiveGate?.await()
        if (placeResult == PlaceResult.Saved) place(chatId) { it.copy(archivedAt = if (archived) Fixtures.NOW else null) }
        return placeResult
    }

    private fun place(chatId: SessionId, change: (ChatSummary) -> ChatSummary) {
        chats.value = chats.value.map { if (it.id == chatId) change(it) else it }
    }

    override suspend fun markAllRead(chatIds: Collection<SessionId>): MarkAllReadResult {
        read += chatIds.map { it.value }
        return MarkAllReadResult(chatIds.size, emptyList())
    }

    /** Answers given from a list, as (request id, option id or the values). */
    val listAnswers = mutableListOf<Pair<String, Any?>>()
    var listAnswer: ListAnswer = ListAnswer.Done

    override suspend fun answerPermissionAsk(ask: ChatAsk, option: PermissionOption?): ListAnswer {
        listAnswers += ask.requestId to option?.optionId
        return listAnswer
    }

    override suspend fun answerQuestionAsk(ask: ChatAsk, values: List<String>?): ListAnswer {
        listAnswers += ask.requestId to values
        return listAnswer
    }

    private val transcripts = mutableMapOf<String, MutableStateFlow<TranscriptModel>>()
    private val prompts = mutableMapOf<String, MutableStateFlow<PromptState>>()
    private val agents = mutableMapOf<String, AgentId>()

    val selected = mutableListOf<ProjectId?>()
    val submitted = mutableListOf<Triple<String, AgentId, String>>()
    val newChats = mutableListOf<Pair<Project?, String>>()
    val stops = mutableListOf<String>()
    val answers = mutableListOf<Pair<String, String?>>()
    var permissionResult: PermissionResult = PermissionResult.Answered

    /** Set: the answers of this phone reach the computer, and its reply waits for this. */
    var replies: CompletableDeferred<Unit>? = null

    /** `answerInstall` calls as (request id, answer). */
    val installAnswers = mutableListOf<Pair<String, InstallAnswer>>()
    var installResult: InstallAnswerResult = InstallAnswerResult.Sent

    override suspend fun answerInstall(card: InstallCard, answer: InstallAnswer): InstallAnswerResult {
        installAnswers += card.requestId to answer
        replies?.await()
        return installResult
    }

    /** `answerQuestion` calls as (question id, values); null values is a cancel. */
    val questionAnswers = mutableListOf<Pair<String, List<String>?>>()
    var questionResult: QuestionResult = QuestionResult.Answered
    /** `respondElicitation` calls as (request id, reply). */
    val elicitationReplies = mutableListOf<Pair<String, ElicitationReply>>()
    var elicitationResult: ElicitationResult = ElicitationResult.Answered
    val read = mutableListOf<String>()
    val subagentStops = mutableListOf<Triple<String, String, String>>()
    var subagentStopResult: SubagentStopResult = SubagentStopResult.Sent
    var stopResult: StopResult = StopResult.Stopped
    val renames = mutableListOf<Pair<String, String>>()
    var renameResult: RenameResult = RenameResult.Renamed("renamed")
    val deletes = mutableListOf<String>()
    var deleteResult: DeleteResult = DeleteResult.Deleted
    val closes = mutableListOf<String>()
    val defaults = mutableListOf<String>()
    var defaultResult: SetDefaultResult = SetDefaultResult.Set
    var refreshes = 0
    var newChatResult: NewChatResult = NewChatResult.Started(SessionId("c-new"), AgentId("agent-new"), cwd = null, prompt = null)

    fun live(chatId: String, agent: String = "agent-1") {
        agents[chatId] = AgentId(agent)
    }

    fun transcript(chatId: String, model: TranscriptModel) {
        transcripts[chatId] = MutableStateFlow(model)
    }

    fun transcriptOf(chatId: String) = transcripts.getOrPut(chatId) { MutableStateFlow(Fixtures.transcript(chatId)) }

    override fun selectProject(projectId: ProjectId?) {
        selected += projectId
        projects.value = projects.value.copy(activeProjectId = projectId)
    }

    override suspend fun refresh() {
        refreshes++
    }

    override suspend fun openTranscript(chatId: SessionId, hostAway: Boolean): StateFlow<TranscriptModel> = transcriptOf(chatId.value)

    override fun closeTranscript(chatId: SessionId, keep: Boolean) = Unit

    override suspend fun loadOlder(chatId: SessionId): OlderResult = OlderResult.NoMore

    override fun prompt(chatId: SessionId): StateFlow<PromptState> = promptFlow(chatId.value)

    /** Live controls of the chats this phone opened, by chat id. */
    val liveControls = mutableMapOf<String, MutableStateFlow<SessionControls>>()

    override fun controls(chatId: SessionId): StateFlow<SessionControls> = liveControls.getOrPut(chatId.value) { MutableStateFlow(SessionControls()) }

    /** What the host kept with each chat's history, by chat id. */
    val historyControls = mutableMapOf<String, SessionControls>()

    /** Holds the answer to a [storedControls] read back. */
    var beforeStoredControls: suspend () -> Unit = {}

    /** What the computer has of a chat that is not open, by session; of one that is not here it does not answer. */
    val tails = mutableMapOf<String, TranscriptModel>()

    /** The sessions whose log the computer cannot read, as it says when it is asked. */
    val unreadable = mutableSetOf<String>()

    override suspend fun recorded(chatId: SessionId, keys: Set<String>, sinceMs: Long): Recorded? {
        if (chatId.value in unreadable) return Recorded(emptySet(), known = false)
        val messages = tails[chatId.value]?.items?.filterIsInstance<TranscriptItem.UserMessage>() ?: return null
        return Recorded(messages.map { it.key }.filterTo(HashSet()) { it in keys }, messages.lastOrNull { !it.steered }?.turnId)
    }

    /** Runs before a [chatTail] is answered. */
    var beforeTail: suspend (String) -> Unit = {}

    override suspend fun chatTail(chatId: SessionId, messages: Int): TranscriptModel? {
        beforeTail(chatId.value)
        return tails[chatId.value]
    }

    override suspend fun storedControls(chatId: SessionId): SessionControls? {
        beforeStoredControls()
        return historyControls[chatId.value]
    }

    override fun agentFor(chatId: SessionId): AgentId? = agents[chatId.value]

    /** The `list_agents` snapshot's background commands, by chat id. */
    val background = mutableMapOf<String, HeldBackgroundCommands>()

    override fun backgroundCommands(chatId: SessionId): HeldBackgroundCommands? = background[chatId.value]

    /** The blocks of each submit that carried any, in [submitted]'s order (null for plain text). */
    val submittedBlocks = mutableListOf<PromptBlocks?>()

    /** Set: what every [submit] comes to. Null sends it, or queues it while the chat's turn runs. */
    var submitResult: SubmitResult? = null

    override fun submit(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks?, turnId: TurnId): SubmitResult {
        submitted += Triple(chatId.value, agentId, text)
        submittedBlocks += blocks
        submitResult?.let { return it }
        val flow = promptFlow(chatId.value)
        if (flow.value.running) {
            val queued = QueuedPrompt(turnId.value, text, Fixtures.NOW, blocks)
            flow.update { it.copy(queued = it.queued + queued) }
            return SubmitResult.Queued(queued.id, flow.value.queued.size)
        }
        run(chatId.value, agentId, turnId)
        return SubmitResult.Sent(turnId)
    }

    /** The chats' agent takes messages into its running turn. */
    val steerable = MutableStateFlow(false)

    /** Each message steered into a turn, as (text, blocks). */
    val steers = mutableListOf<Pair<String, PromptBlocks?>>()

    override fun canSteer(chatId: SessionId): Flow<Boolean> = steerable

    override fun steer(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks?, id: TurnId): SubmitResult? {
        val flow = promptFlow(chatId.value)
        if (!flow.value.running) return null
        steers += text to blocks
        val item = QueuedPrompt(id.value, text, Fixtures.NOW, blocks)
        flow.update { it.copy(steering = it.steering + SteeringPrompt(item)) }
        return SubmitResult.Steering(item.id)
    }

    override fun steerQueued(chatId: SessionId, queuedId: String) {
        val flow = promptFlow(chatId.value)
        val item = flow.value.queued.first { it.id == queuedId }
        flow.update { it.copy(queued = it.queued - item) }
        steer(chatId, AgentId("agent-1"), item.text, item.blocks, TurnId(item.id))
    }

    /** [chatId]'s turn [turnId] is open, as the domain leaves it after a send. */
    private fun run(chatId: String, agentId: AgentId, turnId: TurnId) {
        agents[chatId] = agentId
        promptFlow(chatId).update { it.copy(running = true, turnId = turnId, route = PromptRoute.Open(agentId), lastError = null) }
    }

    fun promptFlow(chatId: String): MutableStateFlow<PromptState> = prompts.getOrPut(chatId) { MutableStateFlow(PromptState()) }

    /** The host records [turnId] ([chatId]'s open turn) as saying [text] and streams it to every client. */
    fun echo(
        chatId: String,
        text: String,
        turnId: TurnId = checkNotNull(promptFlow(chatId).value.turnId),
        blocks: List<ContentBlock> = listOf(ContentBlock.Text(text)),
    ) = transcriptOf(chatId).update {
        val message = TranscriptItem.UserMessage(
            key = "turn:${turnId.value}",
            seq = it.items.size + 1L,
            turnId = turnId,
            blocks = blocks,
            text = text,
            atMs = Fixtures.NOW,
        )
        it.copy(items = it.items + message, openTurn = turnId, runState = RunState.Running)
    }

    /** What the phone knows of each provider's accounts, and which of them were read. */
    val accountStates = mutableMapOf<AccountProvider, MutableStateFlow<AccountsState>>()
    val accountReads = mutableListOf<AccountProvider>()

    fun accountState(provider: AccountProvider) = accountStates.getOrPut(provider) { MutableStateFlow(AccountsState.Unsupported) }

    override fun accountsOf(provider: AccountProvider): Flow<AccountsState> = accountState(provider)

    override suspend fun loadAccounts(provider: AccountProvider) {
        accountReads += provider
    }

    /** The accounts the agents run on, where the phone knows it. */
    val accountsInUse = MutableStateFlow<Map<SessionId, AccountId>>(emptyMap())
    override fun accountOn(chatId: SessionId): Flow<AccountId?> = accountsInUse.map { it[chatId] }

    val limits = MutableStateFlow<Map<SessionId, ChatLimit>>(emptyMap())
    override fun limit(chatId: SessionId): Flow<ChatLimit?> = limits.map { it[chatId] }

    /** Each move to another account, and what it comes to. */
    val moves = mutableListOf<Pair<ChatLimit, AccountId>>()
    var moveResult: suspend (ChatLimit, AccountId) -> MoveResult = { limit, to -> MoveResult.Moved(limit.alternatives.first { it.id == to }) }

    override suspend fun goOn(chatId: SessionId, limit: ChatLimit, to: AccountId): MoveResult {
        moves += limit to to
        movingChats.update { it + (chatId to to) }
        return moveResult(limit, to).also { movingChats.update { it - chatId } }
    }

    private val switchFlows = mutableMapOf<String, MutableStateFlow<SwitchState>>()
    override val refusedSettings = MutableSharedFlow<RefusedSetting>(extraBufferCapacity = 8)
    override val switchOutcomes = MutableSharedFlow<SwitchOutcome>(extraBufferCapacity = 8)

    /** Each switch send that reached the gate, as (chat id, draft). */
    val switchSends = mutableListOf<Pair<String, OutgoingPrompt>>()

    /** What a switch send with the gate open comes to; the default continues the chat as `c-switched`. */
    var switchResult: (SessionId) -> SwitchOutcome = { SwitchOutcome.Switched(it, SessionId("c-switched"), markerSaved = true, handoffError = null) }

    fun switchFlow(chatId: String): MutableStateFlow<SwitchState> = switchFlows.getOrPut(chatId) { MutableStateFlow(SwitchState.Idle) }

    override fun switchState(chatId: SessionId): StateFlow<SwitchState> = switchFlow(chatId.value)

    override fun armSwitch(chatId: SessionId, target: SwitchTarget, gate: SwitchGateInputs): SwitchBlock? {
        val block = gateOf(chatId, target, gate)?.takeUnless { it.passes }
        switchFlow(chatId.value).value = if (block == null) SwitchState.Armed(target) else SwitchState.Idle
        return block
    }

    override fun cancelSwitch(chatId: SessionId) {
        val flow = switchFlow(chatId.value)
        if (flow.value !is SwitchState.Armed) return
        flow.value = SwitchState.Idle
        switchOutcomes.tryEmit(SwitchOutcome.Cancelled(chatId))
    }

    override fun runSwitch(chatId: SessionId, draft: OutgoingPrompt, gate: SwitchGateInputs, turnId: TurnId) {
        val flow = switchFlow(chatId.value)
        val target = flow.value.armedTarget ?: return
        switchSends += chatId.value to draft
        val block = gateOf(chatId, target, gate)
        if (block != null) {
            if (!block.passes) flow.value = SwitchState.Idle
            switchOutcomes.tryEmit(SwitchOutcome.Refused(chatId, block))
            return
        }
        val end = {
            flow.value = SwitchState.Idle
            val outcome = switchResult(chatId)
            if (outcome is SwitchOutcome.Switched && outcome.handoffError == null) run(outcome.to.value, AgentId("agent-switched"), turnId)
            switchOutcomes.tryEmit(outcome)
            Unit
        }
        if (!switchTakesLong) return end()
        flow.value = SwitchState.Running(target, SwitchAttempt(CommandId("spawn"), CommandId("create"), CommandId("record"), CommandId("kill"), turnId), SwitchStep.Spawning)
        switchEnds = end
    }

    /** Set: the other agent starts until [switchEnds] is called, whatever becomes of the window. */
    var switchTakesLong = false
    var switchEnds: () -> Unit = {}

    private fun gateOf(chatId: SessionId, target: SwitchTarget, gate: SwitchGateInputs): SwitchBlock? = switchGate(
        gate,
        chats.value.firstOrNull { it.id == chatId }?.agentConfigId,
        target,
        agentEntries.value.firstOrNull { it.configId == target.configId },
    )

    override fun cancelQueued(chatId: SessionId, queuedId: String) {
        val flow = prompts[chatId.value] ?: return
        flow.value = flow.value.copy(
            queued = flow.value.queued.filterNot { it.id == queuedId },
            steering = flow.value.steering.filterNot { it.prompt.id == queuedId && it.stage == SteerStage.Doubt },
        )
    }

    override fun moveQueued(chatId: SessionId, queuedId: String, toIndex: Int) {
        val flow = prompts[chatId.value] ?: return
        val queue = flow.value.queued.toMutableList()
        val item = queue.firstOrNull { it.id == queuedId } ?: return
        queue.remove(item)
        queue.add(toIndex.coerceIn(0, queue.size), item)
        flow.value = flow.value.copy(queued = queue)
    }

    override suspend fun stop(chatId: SessionId): StopResult {
        stops += chatId.value
        return stopResult
    }

    override suspend fun answerPermission(requestId: String, agentId: AgentId?, optionId: String?): PermissionResult {
        answers += requestId to optionId
        replies?.await()
        return permissionResult
    }

    override suspend fun answerQuestion(questionId: String, agentId: AgentId?, values: List<String>?): QuestionResult {
        questionAnswers += questionId to values
        replies?.await()
        return questionResult
    }

    override suspend fun respondElicitation(requestId: String, agentId: AgentId, reply: ElicitationReply): ElicitationResult {
        elicitationReplies += requestId to reply
        replies?.await()
        return elicitationResult
    }

    /** The blocks each [newChat] carried, in [newChats]'s order. */
    val newChatBlocks = mutableListOf<PromptBlocks?>()

    /** The model id and its settings each [newChat] asked for, in [newChats]'s order. */
    val newChatPicks = mutableListOf<Pair<String?, List<Pair<String, JsonPrimitive>>>>()

    /** The (folder, mode id) each [newChat] asked for; a null folder is the project's own. */
    val newChatPlaces = mutableListOf<Pair<String?, String?>>()

    /** Whether the user picked the mode of each [newChat]. */
    val newChatModesPicked = mutableListOf<Boolean>()

    /** The project's worktrees, over whatever the test answers; null is a computer without the routes. */
    override var worktrees: WorktreeApi? = null

    override val agentCatalogs = MutableStateFlow<Map<String, AgentCatalog>>(emptyMap())

    /** Holds what the computer keeps of an agent. */
    var beforeCatalog: suspend () -> Unit = {}

    override suspend fun loadCatalog(configId: String) = beforeCatalog()

    /** What the agent answers when it is asked for what it offers; null is a computer that cannot ask. */
    var askResult: AskResult? = null

    /** What the agent answers when it is asked for one model, by the model's id; [askResult] for any other. */
    val askResults = mutableMapOf<String, AskResult>()

    /** The config id and the model of each question. */
    val asked = mutableListOf<Pair<String, String?>>()

    /** Set: one question after the other, and of those that wait only the last one is answered, as by the app's own asker. */
    var asksOneAtATime = false
    private val askTurn = Mutex()

    override suspend fun askAgent(project: Project, entry: ComposerAgentEntry, modelId: String?): AskResult? = ask(entry.configId, modelId)

    override suspend fun askSettings(chat: ChatSummary, modelId: String): AskResult? = ask(chat.agentConfigId.orEmpty(), modelId).also { answer ->
        if (answer is AskResult.Offered) liveControls[chat.id.value]?.update { if (it.currentModelId == modelId) answer.controls else it }
    }

    private suspend fun ask(configId: String, modelId: String?): AskResult? {
        asked += configId to modelId
        val mine = asked.size
        if (!asksOneAtATime) return answer(configId, modelId)
        return askTurn.withLock { if (mine == asked.size) answer(configId, modelId) else AskResult.Overtaken }
    }

    private suspend fun answer(configId: String, modelId: String?): AskResult? {
        agentStart()
        val answer = askResults[modelId] ?: askResult
        if (answer is AskResult.Offered) {
            val known = agentCatalogs.value[configId] ?: AgentCatalog()
            agentCatalogs.value += configId to when {
                modelId == null || known == AgentCatalog() -> known.startedWith(answer.controls, Fixtures.NOW)
                else -> known.learned(modelId, answer.controls.modelSettings, Fixtures.NOW)
            }
        }
        return answer
    }

    /** Each time the session for the questions was allowed to stay, or not any more. */
    val keptAsking = mutableListOf<Boolean>()

    override fun keepAsking(open: Boolean) {
        keptAsking += open
    }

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
    ): NewChatResult {
        newChatPlaces += cwd to modeId
        newChatModesPicked += modePicked
        newChats += project to draft
        newChatBlocks += blocks
        newChatPicks += modelId to settings
        agentStart()
        (newChatResult as? NewChatResult.Started)?.let { onCreated(it.chatId) }
        return newChatResult.also { if (it is NewChatResult.Started) run(it.chatId.value, it.agentId, turnId) }
    }

    /** Holds an agent's start: a [newChat] or a [reopen] waits for it. */
    var agentStart: suspend () -> Unit = {}

    /** Set: why a [reopen] does not bring the agent back. */
    var reopenFailure: ReopenResult? = null

    override suspend fun reopen(chat: ChatSummary): ReopenResult {
        agentStart()
        reopenFailure?.let { return it }
        val agent = AgentId("agent-reopened")
        agents[chat.id.value] = agent
        return ReopenResult.AlreadyLive(agent)
    }

    override suspend fun markRead(chatId: SessionId) {
        read += chatId.value
    }

    val picks = mutableListOf<Pair<String, ControlPick>>()

    /** What the agent says to a [pick]. */
    var pickResult: ControlResult = ControlResult.Ok

    /** What came along with each model that was picked. */
    val pickedAlong = mutableListOf<List<ControlPick.Option>>()

    override suspend fun pick(chatId: SessionId, pick: ControlPick, settings: List<ControlPick.Option>): ControlResult {
        picks += chatId.value to pick
        if (pick is ControlPick.Model) pickedAlong += settings
        if (pickResult == ControlResult.Ok && pick is ControlPick.Model) {
            liveControls[chatId.value]?.update { it.copy(models = it.models?.copy(currentModelId = pick.id)) }
        }
        return pickResult
    }

    /** Chats whose agent still has a [pick] to answer. */
    val settling = mutableSetOf<String>()

    override fun readyAgent(chatId: SessionId): AgentId? = agentFor(chatId)?.takeUnless { chatId.value in settling }

    override suspend fun stopSubagent(chatId: SessionId, agentId: AgentId, subagentId: String): SubagentStopResult {
        subagentStops += Triple(chatId.value, agentId.value, subagentId)
        return subagentStopResult
    }

    override suspend fun renameChat(chatId: SessionId, title: String): RenameResult {
        renames += chatId.value to title
        return renameResult
    }

    override suspend fun deleteChat(chatId: SessionId): DeleteResult {
        deletes += chatId.value
        if (deleteResult == DeleteResult.Deleted) chats.value = chats.value.filterNot { it.id == chatId }
        return deleteResult
    }

    var closeResult: CloseResult = CloseResult.Closed

    override suspend fun closeChat(chatId: SessionId): CloseResult {
        closes += chatId.value
        // Its queue goes with it.
        promptFlow(chatId.value).value = PromptState()
        return closeResult
    }

    override suspend fun setDefaultProject(projectId: ProjectId): SetDefaultResult {
        defaults += projectId.value
        return defaultResult
    }

    val projectRenames = mutableListOf<Pair<String, String>>()
    var projectRenameResult: RenameProjectResult = RenameProjectResult.Renamed

    /** Holds the answer of a project rename back. */
    var projectRenameGate: CompletableDeferred<Unit>? = null

    override suspend fun renameProject(projectId: ProjectId, name: String): RenameProjectResult {
        projectRenames += projectId.value to name
        projectRenameGate?.await()
        return projectRenameResult
    }

    /** `http.invoke` bodies the bug report routes answer, in order; none left reads as no answer. */
    val bugReplies = ArrayDeque<String>()
    val bugRoutes = mutableListOf<String>()

    override val bugReports = BugReportApi(
        WorkspaceHttp { request ->
            bugRoutes += request.path
            bugReplies.removeFirstOrNull()?.let { body ->
                WsResult.Ok(HttpInvokeReply(200, emptyMap(), kotlin.io.encoding.Base64.encode(body.encodeToByteArray())))
            } ?: WsResult.Failed(RequestFailure.Closed)
        },
    )
}
