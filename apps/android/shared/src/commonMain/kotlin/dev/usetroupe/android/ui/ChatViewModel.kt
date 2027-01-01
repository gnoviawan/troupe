package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.composer.chatsToRead
import dev.usetroupe.android.core.data.composer.composePrompt
import dev.usetroupe.android.core.data.composer.promptTitleText
import dev.usetroupe.android.core.data.composer.resendPrompt
import dev.usetroupe.android.core.data.connectors.ANSWERED_ELSEWHERE
import dev.usetroupe.android.core.data.connectors.ANSWERED_ELSEWHERE_WHY
import dev.usetroupe.android.core.data.connectors.InstallAnswer
import dev.usetroupe.android.core.data.connectors.InstallAnswerResult
import dev.usetroupe.android.core.data.connectors.InstallOutcome
import dev.usetroupe.android.core.data.connectors.LaunchConnectors
import dev.usetroupe.android.core.data.connectors.RestartBlock
import dev.usetroupe.android.core.data.connectors.RestartCheck
import dev.usetroupe.android.core.data.connectors.answeredElsewhere
import dev.usetroupe.android.core.data.connectors.problem
import dev.usetroupe.android.core.data.connectors.words
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.ChatLimit
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.ControlPick
import dev.usetroupe.android.core.data.domain.ControlResult
import dev.usetroupe.android.core.data.domain.ElicitationReply
import dev.usetroupe.android.core.data.domain.ElicitationResult
import dev.usetroupe.android.core.data.domain.OlderResult
import dev.usetroupe.android.core.data.domain.PermissionResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.PromptError
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionCard
import dev.usetroupe.android.core.data.domain.QuestionResult
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.RefusedSetting
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.SignInState
import dev.usetroupe.android.core.data.domain.SteeringPrompt
import dev.usetroupe.android.core.data.domain.StopResult
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.data.domain.SwitchBlock
import dev.usetroupe.android.core.data.domain.SwitchChain
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.spliced
import dev.usetroupe.android.core.data.session.InMemoryModelUsesStore
import dev.usetroupe.android.core.data.session.ModelUse
import dev.usetroupe.android.core.data.session.ModelUsesStore
import dev.usetroupe.android.core.data.session.last
import dev.usetroupe.android.core.data.session.settingsWith
import dev.usetroupe.android.core.data.workspace.GitCommitContext
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.DraftStay
import dev.usetroupe.android.drafts.Outbox
import dev.usetroupe.android.drafts.sameAs
import dev.usetroupe.android.feature.chat.composer.AddPage
import dev.usetroupe.android.feature.chat.composer.AgentGroup
import dev.usetroupe.android.feature.chat.composer.AgentQuestion
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.AssistLocal
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.ComposerSheet
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.composer.ElicitationEvent
import dev.usetroupe.android.feature.chat.composer.ElicitationForm
import dev.usetroupe.android.feature.chat.composer.InstallAsk
import dev.usetroupe.android.feature.chat.composer.LimitWay
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import dev.usetroupe.android.feature.chat.composer.ModelSheetRoute
import dev.usetroupe.android.feature.chat.composer.PICK_LEFT
import dev.usetroupe.android.feature.chat.composer.PermissionAnswer
import dev.usetroupe.android.feature.chat.composer.PermissionKind
import dev.usetroupe.android.feature.chat.composer.QuestionEvent
import dev.usetroupe.android.feature.chat.composer.answerInOwnWords
import dev.usetroupe.android.feature.chat.composer.answers
import dev.usetroupe.android.feature.chat.composer.ownWords
import dev.usetroupe.android.feature.chat.composer.reduce
import dev.usetroupe.android.feature.chat.composer.withoutOwnWords
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.OlderHistoryPhase
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.transcript.cards.CardHooks
import dev.usetroupe.android.feature.chat.transcript.cards.CardStore
import dev.usetroupe.android.feature.chat.transcript.cards.CardToolCalls
import dev.usetroupe.android.feature.chat.transcript.media.MediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.feature.chat.work.ChatWorkUiState
import dev.usetroupe.android.feature.chat.work.FileDiffUiState
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import dev.usetroupe.android.session.SubagentStopResult
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.shareIn
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** Navigation and side effects the chat asks for. */
sealed interface ChatNav {
    data class Copy(val text: String) : ChatNav

    data class OpenUrl(val url: String) : ChatNav

    /** A line over whatever page is there. */
    data class Say(val line: String) : ChatNav

    /** A new chat where this one runs, its composer seeded with [draft] when set (the chat error screen's secondary). */
    data class NewChat(val draft: String? = null) : ChatNav

    /** The system share sheet with [text] (a message's Share). */
    data class Share(val text: String) : ChatNav

    data object CloseChat : ChatNav

    /** A subagent row or card: the subagent's own chat screen. */
    data class OpenSubagent(val chatId: String, val toolCallId: String) : ChatNav

    /** A changed-file row: that file's diff, among the files of [subagentId] when set. */
    data class OpenDiff(val chatId: String, val path: String, val subagentId: String?) : ChatNav

    /** A file path or file chip in a reply: the file viewer at [line] when set. */
    data class OpenFile(val path: String, val line: Int?) : ChatNav

    /** The lightbox's Save: the reply's image, video or audio into the device's media. */
    data class SaveMedia(val item: ReplyMediaItem) : ChatNav

    /** The lightbox's Share: the reply's media file to the system share sheet. */
    data class ShareMedia(val item: ReplyMediaItem) : ChatNav

    /** The chat on screen switched agents and continues as [chatId]: that chat takes its place. */
    data class Continue(val chatId: String) : ChatNav

    /** "Open in Git" on the Work sheet's Changes tab: the Files tab and its git changes. */
    data object OpenGit : ChatNav

    /** The Settings pages for agents and accounts; Back comes back to the chat. */
    data object Agents : ChatNav

    data object Accounts : ChatNav
}

/**
 * The subagent screen: the main chat's transcript and work surface over the subagent's part of the
 * chat (mockup `d-subagent-detail`). [agentName] is the parent agent, who wrote its prompt.
 * [canStop] offers Stop in the read-only bar that stands in for the composer. [agentLogo] is the
 * agent that runs the subagent, for its header.
 */
data class SubagentScreenState(
    val title: String,
    val parentTitle: String,
    val agentName: String?,
    val transcript: ChatTranscriptUiState,
    val work: ChatWorkUiState,
    val running: Boolean = false,
    val canStop: Boolean = false,
    val stopping: Boolean = false,
    val agentLogo: AgentLogoSpec? = null,
)

/** The composer state this device owns: the draft and the sheet/picker navigation. */
private data class LinkView(val link: LinkState?, val changes: DeviceChangesBannerUi?, val computer: String?)

private data class ComposerLocal(
    val draft: ComposerDraft = ComposerDraft(),
    val sheet: ComposerSheet? = null,
    val pickerOpen: Boolean = false,
    val pickerPath: List<ModelSheetRoute> = emptyList(),
    val pickerQuery: String = "",
    val dismissedError: String? = null,
    /** The failure whose details are open. Another one starts closed. */
    val openError: String? = null,
    val localError: String? = null,
    val localErrorTitle: String = ChatViewModel.SEND_FAILED,
    /** The picks, paging and submit state of each question by its request, also of a chat that was left; the wire card only says what was asked. */
    val questions: Map<String, AgentQuestion> = emptyMap(),
    /** The open elicitation's answers so far and its submit state. */
    val elicitation: ElicitationForm? = null,
    /** The open install request with what was typed into it. */
    val install: InstallAsk? = null,
    /** An install request another device answered first, until it is put away. */
    val installGone: InstallOutcome? = null,
    /** The ended install requests that were put away. They stay so when the chat is opened again. */
    val installsSeen: Set<String> = emptySet(),
    /** The chats whose words go out once the computer has the no to the request in their way. */
    val answering: Set<String> = emptySet(),
    /** The answers to permission requests that are on their way, by request. */
    val permissionsSent: Map<String, PermissionAnswer> = emptyMap(),
    /** The last Stop that failed, by chat. */
    val notStopped: Map<String, NotStopped> = emptyMap(),
    val assist: AssistLocal = AssistLocal(),
    /** What came of going on with another account. */
    val limitAnswer: LimitAnswer? = null,
    /** A restart found work in the background that the page did not show yet, so it asks first. */
    val restartAsks: Boolean = false,
    /** The chat's own draft while a sent message is back in [draft] for Edit and resend (v2 G2). */
    val setAside: ComposerDraft? = null,
    /** Whose draft [own] is on disk; null until that one has been read. */
    val draftOf: DraftKey? = null,
    /** Another one each time a chat is opened. */
    val stay: DraftStay = DraftStay(),
) {
    val editing: Boolean get() = setAside != null

    /** What this chat's draft is, whatever the field holds. */
    val own: ComposerDraft get() = setAside ?: draft

    /** The field holds [draft], which nobody typed there just now. */
    fun showing(draft: ComposerDraft): ComposerLocal = copy(draft = draft, assist = assist.copy(untouched = true))

    fun withOwn(own: ComposerDraft): ComposerLocal = when {
        own == this.own -> this
        editing -> copy(setAside = own)
        else -> showing(own)
    }

    /** The field turns to another [draft]. What is still being added was picked for the one before. */
    private fun turningTo(draft: ComposerDraft) = showing(draft).let { it.copy(assist = it.assist.copy(adding = emptyList())) }

    fun edit(sent: ComposerDraft): ComposerLocal = turningTo(sent).copy(setAside = own)

    /** The chat's own draft is back, ahead of what the edit left in the field. */
    fun editEnded(): ComposerLocal = setAside?.let { turningTo(it.backBefore(draft)).copy(setAside = null) } ?: this

    /** A message that did not go out is back, ahead of what was typed since unless it goes [Returned.behind]. A sent one being edited stays in the field. */
    fun with(back: Returned): ComposerLocal =
        (back.draft?.let { withOwn(if (back.behind) own.backBefore(it) else it.backBefore(own)) } ?: this).copy(localError = back.message, localErrorTitle = back.title)

    /** An answer goes out: that one before it did not is no news any more. */
    fun answersAgain(): ComposerLocal =
        if (ChatViewModel.QUESTION_FAILED == localErrorTitle || ChatViewModel.QUESTION_FAILED == localError) copy(localError = null) else this
}

private fun Map<String, AgentQuestion>.with(question: AgentQuestion?) = if (question == null) this else this + (question.requestId to question)

/** The work surface state this device owns: which diffs the user opened, stops in flight. */
private data class WorkLocal(
    /** Chat id to each opened file's path and the [WorkMapping.fileStamp] it had then. */
    val seen: Map<String, Map<String, String>> = emptyMap(),
    /** Dispatch tool call ids whose stop was sent and not yet confirmed. */
    val stopping: Set<String> = emptySet(),
    /** "Discard all" in flight, or how the last one failed. */
    val discard: DiscardState = DiscardState(),
)

/** Everything one chat's screen is built from, per update. */
private data class ChatInputs(
    val id: String?,
    val workspace: HostWorkspace?,
    val chat: ChatSummary?,
    val projects: ProjectsState,
    val model: TranscriptModel?,
    val prompt: PromptState,
    val controls: SessionControls,
    val entries: List<ComposerAgentEntry>,
    val switch: SwitchState = SwitchState.Idle,
    /** The chat's message that the host has not echoed yet. */
    val pending: PendingSend? = null,
    /** Its messages that wait for the chats they name to be read, behind the queue of [prompt]. */
    val reading: List<QueuedPrompt> = emptyList(),
    /** Its messages that are not on their way and wait. They were typed before all the others. */
    val held: List<Outbox.Message> = emptyList(),
    /** Set while the chat is a new one from this phone: until the host lists it, this is all there is of it. */
    val start: ChatStart? = null,
    val canSteer: Boolean = false,
    val usage: UsageFacts = UsageFacts(),
)

/** What the computer says of the chat's account. */
private data class UsageFacts(
    val accounts: AccountsState? = null,
    val limit: ChatLimit? = null,
    /** The account the chat's agent runs on, where the phone knows it. */
    val runsOn: AccountId? = null,
    val movingTo: AccountId? = null,
    /** The chat restarts for new connectors. */
    val restarting: Boolean = false,
    /** Counts up when the limit's reset passes, so the card says so. */
    val passed: Int = 0,
)

/** An agent that [runs] and has no option for its model has said all there is to set. */
private fun SessionControls.of(runs: Boolean): SessionControls = if (runs && modelOption == null) copy(settingsUnknown = false) else this

/** The new chat [id] while the host does not list it, or not yet by name: the launcher knew the rest. */
private fun ChatInputs.startedFrom(start: ChatStart, id: SessionId): ChatInputs {
    val listed = chat?.let { if (it.title.isBlank()) it.copy(title = start.chat.title) else it }
    return copy(
        chat = listed ?: start.chat.copy(id = id),
        controls = if (controls == SessionControls()) start.controls else controls,
        start = start,
    )
}

/**
 * Until the echo is there, the host's word that the chat works is about the message on its way, not about the turn
 * before it. An agent that says it works outside a turn goes on with that.
 */
private fun ChatInputs.beforeEcho(): ChatInputs {
    val before = model ?: return this
    if (pending == null || before.hostWorks != true || before.agentWorking || before.openTurn != null || before.items.any { it.key == pending.key }) return this
    return copy(model = TranscriptFold.hostActivity(before, works = false))
}

/** What [chatId] shows that the host does not have: the messages on their way, and the key of the prompt that started it. */
private data class Outgoing(val chatId: String?, val pending: PendingSend?, val startKey: String?, val steering: List<SteeringPrompt>)

/** Why [turn] goes on after a Stop. Of the next turn it says nothing. */
private data class NotStopped(val turn: TurnId?, val why: String)

/** The turn that runs: this phone's own from the tap on, any other by the message that started it. */
private fun runningTurn(prompt: PromptState, model: TranscriptModel?): TurnId? =
    prompt.turnId.takeIf { prompt.running }
        ?: (model?.items?.lastOrNull { it is TranscriptItem.UserMessage && !it.steered } as? TranscriptItem.UserMessage)?.turnId

/** What is known of the models of the agents besides what a chat runs on. */
private data class ModelFacts(val catalogs: Pair<HostWorkspace, Map<String, AgentCatalog>>?, val uses: List<ModelUse>, val asks: Map<AskKey, Ask>)

/** What comes back into a chat's composer when a message does not go out. */
private data class Returned(val title: String, val message: String, val draft: ComposerDraft? = null, val behind: Boolean = false)

/** One update's inputs with the work projection of its model, computed once for the transcript and the work chrome. */
private class Projected(val inputs: ChatInputs, val projection: WorkProjection?)

/**
 * What [read] makes of the newest model. Every update that leaves the model alone (a chat list,
 * prompt or picker change, the clock) reuses it.
 * It has no lock, so each one is asked from one place at a time: see where [ChatViewModel] makes them.
 */
internal class ModelMemo<T : Any>(private val read: (TranscriptModel) -> T) {
    private var model: TranscriptModel? = null
    private var value: T? = null

    fun of(model: TranscriptModel?): T? {
        if (model == null) return null
        if (model !== this.model) {
            value = read(model)
            this.model = model
        }
        return value
    }
}

/**
 * One chat on screen: F3a's transcript, F4's composer and picker, and the quiet connection strip.
 * The chat is chosen with [show]; it tells the session manager which chat is visible so it is
 * resubscribed first after a reconnect, and remembers it for process death.
 *
 * The transcript and work projections run on [compute], off the main thread, once per model.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ChatViewModel(
    private val sessions: SessionPort,
    private val lastPlace: LastPlaceStore,
    private val clock: () -> Long = ::epochMillis,
    private val compute: CoroutineDispatcher = Dispatchers.Default,
    /** The new chats on their way ([LauncherViewModel.starts]); each shows here under its own id. */
    private val starts: StateFlow<Map<String, ChatStart>> = MutableStateFlow(emptyMap()),
    private val cardStore: CardStore = CardStore(),
    /** Keeps each chat's unsent message while the app is closed. */
    private val drafts: DraftKeeper? = null,
    /** The shown computer's name, for the row of its files and chats. */
    computerName: Flow<String?> = flowOf(null),
    private val connectors: ConnectorsViewModel? = null,
    /** What the models were last set to, here and in new chats. */
    private val modelUses: ModelUsesStore = InMemoryModelUsesStore(),
    /** Images, posters and durations of replies and attachments, cached across chats and composers. */
    val mediaLoader: ReplyMediaLoader,
    /** The card of a question. A computer's question has one step today; a test asks several. */
    private val questionOf: (QuestionCard) -> AgentQuestion = ChatMapping::question,
    project: (TranscriptModel) -> WorkProjection = WorkMapping::project,
) : ViewModel() {
    private val outbox = drafts?.outbox
    private val window = outbox?.newWindow()

    /** Shared by the transcript and the work chrome. Only the one shared flow asks, on [compute], one model after the other. */
    private val projections = ModelMemo(project)

    /** What [gateInputs] reads of the model. Only the main thread asks: taps, the composer and an open restart question. */
    private val subagentCalls = ModelMemo(WorkMapping::subagentCalls)

    private val chatId = MutableStateFlow<String?>(null)
    private val opening = MutableStateFlow<ChatMapping.Opening>(ChatMapping.Opening.Loading)
    private val modelSource = MutableStateFlow<StateFlow<TranscriptModel>?>(null)
    private val older = MutableStateFlow(OlderHistoryPhase.Idle)
    private val local = MutableStateFlow(ComposerLocal())
    private val workLocal = MutableStateFlow(WorkLocal())
    private var openJob: Job? = null
    private val followed = HashSet<String>()

    /** A chat was opened since the app started, so [lastPlace] has it, or will. */
    private var placeKept = false

    /** The message on its way in each chat, at most one: it outlives a visit to another chat. */
    private val pendings = MutableStateFlow<Map<String, PendingSend>>(emptyMap())

    private val reads = NamedChatReads(viewModelScope, compute)

    /** The [starts] whose message already moved to the host's chat. */
    private val takenOver = HashSet<String>()

    /** What came back for a chat that was not on screen, shown when it opens. */
    private val returned = HashMap<String, Returned>()

    /** Why the host refused each chat's last message, which came back here: Retry on that error must not find an older one. */
    private val refused = HashMap<String, String>()

    private val _nav = MutableSharedFlow<ChatNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<ChatNav> = _nav.asSharedFlow()

    /** Shared: the transcript, composer, work chrome and read marker all read one upstream. */
    private val inputs: Flow<ChatInputs> = combine(sessions.workspace, chatId) { ws, id -> ws to id }
        .flatMapLatest { (ws, id) ->
            if (ws == null || id == null) {
                flowOf(ChatInputs(id, ws, null, ProjectsState(), null, PromptState(), SessionControls(), emptyList()))
            } else {
                val sid = SessionId(id)
                val model = modelSource.flatMapLatest { it ?: flowOf(null) }
                val chat = ws.chats.map { list -> list.firstOrNull { it.id.value == id } }.distinctUntilChanged()
                combine(chat, ws.projects, model, ws.prompt(sid), ws.controls(sid)) { c, p, m, pr, ctl ->
                    ChatInputs(id, ws, c, p, m, pr, ctl, emptyList())
                }.combine(ws.agentEntries) { i, entries -> i.copy(entries = entries) }
                    .combine(ws.switchState(sid)) { i, switch -> i.copy(switch = switch) }
                    .combine(ws.canSteer(sid)) { i, canSteer -> i.copy(canSteer = canSteer) }
                    .combine(usageOf(ws, sid, chat)) { i, usage -> i.copy(usage = usage) }
                    .combine(starts.map { it.startOf(id) }.distinctUntilChanged()) { i, start -> if (start == null) i else i.startedFrom(start, sid) }
                    .combine(pendings.map { it[id] }.distinctUntilChanged()) { i, pending -> i.copy(pending = pending ?: i.start?.send?.takeIf { i.start.id == id }) }
                    .combine(reads.rows.map { it[id].orEmpty() }.distinctUntilChanged()) { i, reading -> i.copy(reading = reading) }
                    .combine(outbox?.heldIn(ws, sid) ?: flowOf(emptyList())) { i, held -> i.copy(held = held) }
            }
        }
        .shareIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), replay = 1)

    private fun usageOf(ws: HostWorkspace, id: SessionId, chat: Flow<ChatSummary?>): Flow<UsageFacts> {
        val accounts = chat.map { AccountProvider.forConfig(it?.agentConfigId) }.distinctUntilChanged()
            .flatMapLatest { provider -> provider?.let(ws::accountsOf) ?: flowOf(null) }
        // The computer's chat has to be open before its limit can be asked for.
        val limit = modelSource.flatMapLatest { if (it == null) flowOf(null) else ws.limit(id) }.transformLatest { limit ->
            emit(limit to 0)
            val wait = limit?.resetsAt?.minus(clock()) ?: return@transformLatest
            if (wait > 0) {
                delay(wait)
                emit(limit to 1)
            }
        }
        return combine(accounts, limit, ws.accountOn(id), ws.movingChats.map { it[id] }, ws.restartingChats.map { id in it }) { a, (l, passed), runsOn, to, restarting ->
            UsageFacts(a, l, runsOn, to, restarting, passed)
        }.distinctUntilChanged()
    }

    private val projected: Flow<Projected> = inputs
        .map(ChatInputs::beforeEcho)
        .map { Projected(it, projections.of(it.model)) }
        .flowOn(compute)
        .shareIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), replay = 1)

    private val link: Flow<LinkState?> = combine(sessions.links, sessions.activeHostId) { links, id -> id?.let { links[it] } }

    /** The shown host's link with this device's request to make changes on it. */
    private val linkView: Flow<LinkView> = combine(link, sessions.deviceChanges, sessions.activeHostId, computerName) { link, changes, id, computer ->
        LinkView(link, id?.let { changes[it] }, computer)
    }

    /** The transcript's link cards ask the shown host (`POST /link/preview`). */
    val linkPreviews = HostLinkPreviews { sessions.workspace.value?.linkPreviews }

    /** The tool calls of [cardStore]'s cards, which end with it. A card's chat is found again for each call. */
    private val cardCalls = CardToolCalls(
        cardStore,
        HostCardTools(
            chat = { key ->
                val ws = sessions.workspace.value
                val chat = ws?.chats?.value?.firstOrNull { cardChat(ws, it.id.value) == key }
                val api = ws?.cardTools
                if (chat == null || api == null) null else HostCardTools.Target(api, chat.id.value, chat.projectId?.value)
            },
            connected = { sessions.activeHostId.value?.let { sessions.links.value[it] } is LinkState.Connected },
        ),
        viewModelScope,
    )

    private fun cardChat(ws: HostWorkspace, id: String) = "${ws.hostId}/$id"

    /** What the shown chat's cards read and ask; null while "Cards in replies" is off. */
    val cards: StateFlow<CardHooks?> = combine(sessions.workspace, chatId) { ws, id -> ws to id }
        .flatMapLatest { (ws, id) ->
            if (ws == null || id == null) return@flatMapLatest flowOf(null)
            val chat = cardChat(ws, id)
            val hooks = CardHooks(
                cardStore,
                chat,
                onSend = { sendText(ws, SessionId(id), it) },
                onReads = { _, reads -> cardCalls.read(chat, reads) },
                onCall = { ask, then -> cardCalls.call(chat, ask, then) },
            )
            ws.cards.map { on -> hooks.takeIf { on } }
        }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    /** [local] each time that something in it changes the transcript, not at every letter of the draft. */
    private val beside = local.distinctUntilChangedBy { Triple(it.editing, it.localError, it.dismissedError) }

    /** The transcript as the host has it, by chat id. */
    private val hosted: Flow<Pair<String?, ChatTranscriptUiState>> = combine(projected, opening, older, link, beside) { p, open, olderPhase, linkState, l ->
        val i = p.inputs
        val projectName = i.chat?.projectId?.let { pid -> i.projects.projects.firstOrNull { it.id == pid }?.name }
        i.id to ChatMapping.transcript(
            i.model,
            open,
            olderPhase,
            projectName,
            quick = i.chat?.quick == true,
            projection = p.projection,
            agent = agentEntry(i)?.let(::transcriptAgent),
            canWrite = ShellMapping.canWrite(linkState),
            chatTitle = i.chat?.displayTitle,
            agentNames = agentNames(i.entries),
            cardOnTurn = cardOnTurn(i, l),
        ).copy(editing = l.editing, chatId = i.id, place = i.workspace?.let { MediaPlace(it.hostId, i.chat?.cwd) })
    }.flowOn(compute)

    /**
     * [hosted] with the message on its way. That one skips [compute], so its row, the composer's
     * emptied field and the spinner in Send are all in the frame after the tap.
     */
    val transcript: StateFlow<ChatTranscriptUiState> = combine(
        hosted,
        inputs.map { Outgoing(it.id, it.pending, it.start?.send?.key, it.prompt.steering) }.distinctUntilChanged(),
        link.map { it is LinkState.Connected }.distinctUntilChanged(),
        sessions.workspace.flatMapLatest { it?.composerConnectors?.holdsStart ?: flowOf(false) }.distinctUntilChanged(),
    ) { (id, state), out, linked, connectorsLate ->
        // Between two chats, or two sessions of one, the last frame stays until both are of the new one.
        if (id == out.chatId) ChatMapping.sending(state, out.pending, linked, out.startKey, connectorsLate).withSteering(out.steering) else null
    }.filterNotNull().stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ChatTranscriptUiState(phase = ChatPhase.Restoring))

    private val assistSource = ComposerAssistSource(viewModelScope, inputs.map(::assistTarget), local.map { AssistLook(it.draft, it.assist) }, computerName, connectors)

    private val asks = Asks()
    private val pickers = Pickers(compute)

    private val modelFacts: Flow<ModelFacts> = combine(
        sessions.workspace.flatMapLatest<HostWorkspace?, Pair<HostWorkspace, Map<String, AgentCatalog>>?> { ws ->
            if (ws == null) flowOf(null) else ws.agentCatalogs.map { ws to it }
        },
        modelUses.uses,
        asks.now,
        ::ModelFacts,
    )

    val composer: StateFlow<ComposerUiState> = combine(inputs, local, linkView, assistSource.menus, modelFacts, ::composerOf)
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ComposerUiState(picker = emptyPicker()))

    /**
     * The top bar's branch (`describeProjectSubtitle`): a worktree chat's own, else the project
     * folder's from `/git/commit-context`, asked again after each turn ends. Null shows the project alone.
     * Until the computer answers it is what that folder was on last, so the status after it stays where it is.
     */
    val branch: StateFlow<String?> = inputs
        .map { i -> i.workspace?.let { ws -> branchSource(i.chat)?.let { ws to it } } }
        .distinctUntilChanged()
        .flatMapLatest<Pair<HostWorkspace, BranchSource>?, String?> { target ->
            val (ws, source) = target ?: return@flatMapLatest flowOf(null)
            when (source) {
                is BranchSource.Named -> flowOf(source.label)
                is BranchSource.Folder -> inputs.map { it.chat?.turnEnd }
                    .distinctUntilChanged()
                    .mapLatest { folderBranch(ws.files.commitContext(source.cwd)) }
                    .onEach { lastBranch[ws.hostId to source.cwd] = it }
                    .onStart { emit(lastBranch[ws.hostId to source.cwd]) }
            }
        }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    private val lastBranch = mutableMapOf<Pair<String, String>, String?>()

    /** The clock the work rows read: ticks every second while the turn or a subagent runs. */
    private val ticks: Flow<Long> = inputs
        .map { it.pending != null || it.model?.let(WorkMapping::needsClock) == true }
        .flowOn(compute)
        .distinctUntilChanged()
        .transformLatest { live ->
            emit(clock())
            while (live) {
                delay(TICK_MS)
                emit(clock())
            }
        }

    /** The open chat's uncommitted files, for the Changes list (a quick chat has none). */
    private val git = ChatGitSource(
        viewModelScope,
        projected.map { p ->
            val chat = p.inputs.chat
            GitTarget(
                api = p.inputs.workspace?.files,
                cwd = chat?.cwd?.takeIf { !chat.quick },
                refreshKey = WorkMapping.gitRefreshKey(p.inputs.model, p.projection?.calls.orEmpty()),
            )
        },
    )

    /** The work line and the Work sheet around the open chat (F3b `ChatWorkScreen`). */
    val work: StateFlow<ChatWorkUiState> = combine(projected, link, workLocal, ticks, git.changes) { p, link, w, now, gitChanges ->
        val i = p.inputs
        val id = i.chat?.id ?: chatId.value?.let(::SessionId)
        val liveAgent = id?.let { i.workspace?.agentFor(it) }
        val canControl = liveAgent != null && (link as? LinkState.Connected)?.write == true
        WorkMapping.work(
            model = i.model,
            chat = i.chat,
            agentLive = liveAgent != null,
            canControl = canControl,
            nowMs = now,
            seen = id?.let { w.seen[it.value] }.orEmpty(),
            stopping = w.stopping,
            background = WorkMapping.backgroundCommandsFor(liveAgent, id?.let { i.workspace?.backgroundCommands(it) }, i.model?.backgroundCommands),
            agentName = agentEntry(i)?.name,
            projection = p.projection,
            entries = i.entries,
            agentLogo = agentEntry(i)?.let(ChatMapping::logo),
            git = gitChanges,
            discard = w.discard,
        ).copy(
            canReply = (link as? LinkState.Connected)?.write != false,
            canOpenGit = ShellMapping.projectOf(i.chat, i.projects) != null,
        )
    }.flowOn(compute).stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ChatWorkUiState(canOpenFiles = false, canOpenGit = false))

    /** How far a dropped link has come, from the moment the header says it; null while there is nothing to say. */
    val drop: StateFlow<ReconnectEscalation.Stage?> = sessions.shownLink
        .map { shown -> shown.stage?.takeIf { it != ReconnectEscalation.Stage.Quiet } }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    /** The top bar's status after the place. */
    val status: StateFlow<ChatHeaderStatus?> = combine(transcript, composer, drop) { t, c, d ->
        headerStatus(t.phase, c, d)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    /**
     * The subagent dispatched by [dispatchId], as a chat of its own ([SubagentLens]). It has no
     * composer: nothing on the wire sends to a subagent, only its parent agent does. Its prompt
     * reads "From <parent agent>", and the strip's Parent segment goes back to the parent chat.
     */
    fun subagent(dispatchId: String): Flow<SubagentScreenState> = combine(projected, opening, link, workLocal, ticks) { p, open, link, w, now ->
        val i = p.inputs
        val id = i.chat?.id ?: chatId.value?.let(::SessionId)
        val agentLive = id != null && i.workspace?.agentFor(id) != null
        val lens = i.model?.let { SubagentLens.of(it, dispatchId, agentLive) }
        val projection = lens?.model?.let(WorkMapping::project)
        val opened = when {
            open != ChatMapping.Opening.Open -> open
            i.model != null && lens == null -> ChatMapping.Opening.Failed(SUBAGENT_GONE)
            else -> open
        }
        val parentTitle = i.chat?.displayTitle ?: i.model?.title?.let(::promptTitleText) ?: "this chat"
        val agentName = agentEntry(i)?.name
        val chatLogo = agentEntry(i)?.let(ChatMapping::logo)
        val canControl = agentLive && (link as? LinkState.Connected)?.write == true
        val work = WorkMapping.work(
            model = lens?.model,
            chat = i.chat,
            agentLive = agentLive,
            canControl = canControl,
            nowMs = now,
            seen = id?.let { w.seen[it.value] }.orEmpty(),
            stopping = w.stopping,
            agentName = agentName,
            projection = projection,
            entries = i.entries,
            agentLogo = chatLogo,
        ).copy(canReply = false, canOpenGit = ShellMapping.projectOf(i.chat, i.projects) != null)
        val dispatch = p.projection?.calls?.firstOrNull { it.toolCallId == dispatchId }
        val transcript = ChatMapping.transcript(lens?.model, opened, OlderHistoryPhase.Idle, projectName = null, quick = false, projection = projection)
        val status = dispatch?.let { call -> i.model?.let { WorkMapping.subagentStatusIn(it, call, agentLive) } }
        SubagentScreenState(
            title = lens?.title ?: "Subagent",
            parentTitle = parentTitle,
            agentName = agentName,
            transcript = transcript.copy(
                editEnabled = false,
                place = i.workspace?.let { MediaPlace(it.hostId, i.model?.let { chat -> SubagentLens.folder(chat, dispatchId) } ?: i.chat?.cwd) },
                rows = transcript.rows.map { row -> if (row is TranscriptRow.User) row.copy(from = agentName ?: PARENT_AGENT) else row },
            ),
            work = work,
            running = status == SubagentStatus.Running,
            canStop = canControl && status == SubagentStatus.Running && dispatch?.subagent?.canStop == true,
            stopping = dispatchId in w.stopping,
            agentLogo = dispatch?.let { WorkMapping.subagentLogo(it, i.entries, chatLogo) },
        )
    }.flowOn(compute)

    /** One changed file's diff, among the chat's files or, with [subagentId], that subagent's. */
    fun diff(path: String, subagentId: String?): Flow<FileDiffUiState?> = projected.map { p ->
        val model = p.inputs.model ?: return@map null
        val calls = if (subagentId == null) {
            p.projection?.calls ?: WorkMapping.toolCalls(model)
        } else {
            SubagentLens.of(model, subagentId, agentLive = false)?.let { WorkMapping.toolCalls(it.model) } ?: return@map null
        }
        DiffMapping.file(calls, p.inputs.chat?.cwd.orEmpty(), path)
    }.flowOn(compute)

    init {
        viewModelScope.launch { modelSource.collectLatest { it?.let { models -> followQuestions(models) } } }
        if (drafts != null) {
            viewModelScope.launch {
                local.map { it.draftOf to it.own }.distinctUntilChanged().collect { (key, own) -> if (key != null) drafts.changed(key, own) }
            }
            viewModelScope.launch {
                drafts.rewritten.collect { key ->
                    val own = drafts.load(key) ?: ComposerDraft()
                    local.update { if (it.draftOf == key) it.withOwn(own) else it }
                }
            }
        }
        if (outbox != null) {
            viewModelScope.launch {
                combine(sessions.workspace, local.map { it.draftOf as? DraftKey.Chat }.distinctUntilChanged()) { ws, chat -> if (ws != null && chat != null && chat.hostId == ws.hostId) ws to chat else null }
                    .collectLatest { shown ->
                        val (ws, chat) = shown ?: return@collectLatest
                        outbox.noteIn(ws, SessionId(chat.chatId)).filterNotNull().collect { why ->
                            local.update { if (it.draftOf == chat) it.with(Returned(SEND_FAILED, why)) else it }
                            outbox.noteShown(ws, SessionId(chat.chatId))
                        }
                    }
            }
            // A message that is asked about waits above the composer. It is on its way no more.
            viewModelScope.launch {
                outbox.held.collect { all ->
                    val ids = all.values.flatMapTo(HashSet()) { held -> held.map { it.id } }
                    pendings.update { sent -> if (sent.values.none { it.turnId.value in ids }) sent else sent.filterValues { it.turnId.value !in ids } }
                }
            }
            viewModelScope.launch {
                outbox.back.collect { id -> pendings.update { sent -> sent.filterValues { it.turnId.value != id } } }
            }
        }
        // A list can be behind the refusal, so only what comes back after it was gone counts.
        viewModelScope.launch {
            local.map { it.limitAnswer }.distinctUntilChanged().collectLatest { answer ->
                val back = when (val need = answer?.needs) {
                    null -> return@collectLatest
                    LimitAnswer.Need.Rights -> link.map { (it as? LinkState.Connected)?.write == true }
                    is LimitAnswer.Need.SignIn -> inputs.map { i -> (i.usage.accounts as? AccountsState.Loaded)?.value?.find(need.account)?.signIn == SignInState.SignedIn }
                }
                back.dropWhile { it }.first { it }
                local.update { if (it.limitAnswer == answer) it.copy(limitAnswer = null) else it }
            }
        }
        // The question of a restart is about the work of that moment, on the page that asked it.
        viewModelScope.launch {
            local.map { it.restartAsks }.distinctUntilChanged().collectLatest { asks ->
                if (!asks) return@collectLatest
                val left = local.map { it.assist.page != AddPage.Connectors }
                val ended = inputs.map { i -> i.workspace == null || i.chat == null || (restartCheck(i.workspace, i.chat) as? RestartCheck.Ready)?.stopsBackgroundWork != true }.dropWhile { it }
                merge(left, ended).first { it }
                local.update { it.copy(restartAsks = false) }
            }
        }
        // A chat that turns unread while it is on screen is read.
        viewModelScope.launch {
            inputs.map { it.workspace to it.chat?.takeIf { chat -> chat.unread } }
                .distinctUntilChanged()
                .collect { (ws, chat) -> if (ws != null && chat != null) ws.markRead(chat.id) }
        }
        // A chat the list folds into a newer session (a switch made here or anywhere, landing while
        // it is on screen or before the list had loaded) moves to that session.
        viewModelScope.launch {
            combine(sessions.workspace.flatMapLatest { it?.chats ?: flowOf(emptyList()) }, chatId) { chats, id ->
                id?.let { newerOf(chats, it) }
            }
                .distinctUntilChanged()
                .collect { newer -> if (newer != null) follow(SessionId(newer)) }
        }
        viewModelScope.launch {
            sessions.workspace.flatMapLatest { it?.switchOutcomes ?: emptyFlow() }.collect(::onSwitchOutcome)
        }
        viewModelScope.launch {
            sessions.workspace.flatMapLatest { ws -> if (ws == null) emptyFlow() else ws.refusedSettings.map { ws to it } }
                .collect { (ws, setting) -> onRefusedSetting(ws, setting) }
        }
        viewModelScope.launch {
            starts.collect { all -> all.values.forEach { start -> start.startedAs?.let { takeOver(start, it) } } }
        }
        // The host's echo takes the message's place, so that has to be on screen first. A turn that
        // ends without one never had it, but its end can overtake the echo: it waits a moment.
        viewModelScope.launch {
            inputs.map(::settled).distinctUntilChanged().collectLatest { end ->
                if (end == null) return@collectLatest
                when (end.how) {
                    Settled.How.Echoed -> withTimeoutOrNull(ECHO_DRAWN_MS) {
                        transcript.first { shown -> shown.rows.any { it is TranscriptRow.User && it.key == end.send.key && !it.pending } }
                    }
                    Settled.How.Queued -> Unit
                    is Settled.How.Ended -> delay(ECHO_GRACE_MS)
                }
                pendings.update { if (it[end.chatId] == end.send) it - end.chatId else it }
                if (end.how == Settled.How.Echoed) outbox?.done(end.send.turnId.value)
                val error = (end.how as? Settled.How.Ended)?.error ?: return@collectLatest
                refused[end.chatId] = error.message
                // Nobody refused it, so the computer can have it: the outbox asks.
                if (error.unsure && outbox != null && !end.send.restore.isBlank) return@collectLatest
                giveBack(end.chatId, Returned(SEND_FAILED, error.message, end.send.restore), end.send.turnId)
            }
        }
    }

    /** [how] the message on its way in the chat on screen ended. */
    private data class Settled(val chatId: String, val send: PendingSend, val how: How) {
        sealed interface How {
            data object Echoed : How

            /** A busy host turned it down and it waits in the queue, which shows it. */
            data object Queued : How

            data class Ended(val error: PromptError?) : How
        }
    }

    /** Null while the message is still on its way, or its chat has not loaded far enough to tell. */
    private fun settled(i: ChatInputs): Settled? {
        val send = i.pending?.takeIf { it.stage is PendingSend.Stage.Sent } ?: return null
        val id = i.id ?: return null
        val model = i.model?.takeIf { it.chatId.value == id && !it.fromCache && !it.catchingUp } ?: return null
        // [ChatInputs.prompt] can be from before the send that [ChatInputs.pending] is of, so read the state itself.
        // Only a message put back in the queue leaves no turn open: one that ends opens the next queued one's.
        val prompt = i.workspace?.prompt(SessionId(id))?.value ?: return null
        val how = when {
            model.items.any { it.key == send.key } -> Settled.How.Echoed
            prompt.turnId == send.turnId -> return null
            prompt.turnId == null && prompt.lastError == null && prompt.queued.isNotEmpty() -> Settled.How.Queued
            else -> Settled.How.Ended(prompt.lastError)
        }
        return Settled(id, send, how)
    }

    override fun onCleared() {
        window?.let { outbox?.closed(it) }
    }

    /** The chat behind [start] exists now: its message moves there, and so does the screen that shows it. */
    private fun takeOver(start: ChatStart, chatId: SessionId) {
        val first = takenOver.add(start.id)
        if (first) pendings.update { it + (chatId.value to start.send.sentAt(clock())) }
        if (first) start.refused?.let { giveBack(chatId.value, Returned(notChanged(it.pick), it.message)) }
        if (this.chatId.value == start.id) return follow(chatId)
        if (first && drafts != null) viewModelScope.launch { drafts.move(listOf(start.draftKey), DraftKey.Chat(start.hostId, chatId.value)) }
    }

    /**
     * Shows [requested] (null: no chat). Idempotent for the same chat. A chat that switched agents
     * shows as its newest session, the one the chat list's row stands for, with the earlier ones
     * drawn above it.
     */
    fun show(requested: String?) {
        val start = chatId.value?.let { starts.value[it] }
        val created = start?.startedAs
        if (created != null && created.value == requested) return takeOver(start, created)
        val id = requested?.let(::newestOf)
        if (chatId.value == id && opening.value !is ChatMapping.Opening.Failed) return
        followed.clear()
        id?.let(followed::add)
        open(id)
    }

    /**
     * Shows [requested] before its page slides in. A chat closed lately has its messages already, so
     * this returns once the page can draw them; any other returns at once and loads on its page.
     */
    suspend fun showBeforePage(requested: String) {
        show(requested)
        val id = chatId.value
        if (opening.value != ChatMapping.Opening.Open) return
        withTimeoutOrNull(REOPEN_READY_MS) {
            combine(transcript, composer) { t, _ -> t.chatId == id && t.phase == ChatPhase.Ready }.first { it }
        }
    }

    /** Shows the new chat [startId] and returns once its message is in the state the screen draws. */
    suspend fun showStart(startId: String) {
        show(startId)
        val key = starts.value[startId]?.send?.key ?: return
        withTimeoutOrNull(START_READY_MS) {
            combine(transcript, composer, status) { t, c, s -> t.pendingKey == key && c.sending && s != null }.first { it }
        }
    }

    /**
     * [continuing]: [id] is the chat on screen under another session id, so what is on screen (its
     * transcript, the draft being typed) stays until the new session's transcript has loaded.
     */
    private fun open(id: String?, continuing: Boolean = false) {
        val previous = chatId.value
        if (!continuing && previous != null) leaveQuestion(previous)
        if (!continuing) leavePicks()
        if (previous != null && previous != id) sessions.workspace.value?.closeTranscript(SessionId(previous))
        chatId.value = id
        val back = id?.let { returned.remove(it) }
        val kept = if (continuing) local.value else with(local.value) {
            ComposerLocal(dismissedError = id?.let(refused::get), permissionsSent = permissionsSent, answering = answering, questions = questions, installsSeen = installsSeen, notStopped = notStopped)
        }
        local.value = if (back == null) kept else kept.with(back)
        workLocal.update { it.copy(stopping = emptySet()) }
        older.value = OlderHistoryPhase.Idle
        openJob?.cancel()
        if (!continuing) modelSource.value = null
        if (id == null) return
        if (ChatStart.isStart(id)) {
            // The host has no such chat yet: nothing to load, remember or resubscribe.
            modelSource.value = MutableStateFlow(TranscriptModel(SessionId(id), hasOlder = false))
            opening.value = ChatMapping.Opening.Open
            starts.value[id]?.let { start -> openJob = viewModelScope.launch { holdDraft(start.draftKey, flowOf(emptyList())) } }
            return
        }
        if (!continuing || modelSource.value == null) opening.value = ChatMapping.Opening.Loading
        placeKept = true
        openJob = viewModelScope.launch {
            val ws = sessions.workspace.filterNotNull().first()
            sessions.setVisibleChats(ws.hostId, listOf(SessionId(id)))
            launch { holdDraft(DraftKey.Chat(ws.hostId, id), earlierNames(ws, id)) }
            // Beside the open, not before it: a chat closed lately opens without waiting for the disk.
            launch { keepPlace { it.copy(hostId = ws.hostId, chatId = id) } }
            try {
                val model = ws.openTranscript(SessionId(id), hostAway = sessions.links.value[ws.hostId] !is LinkState.Connected)
                modelSource.value = model
                opening.value = ChatMapping.Opening.Open
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                opening.value = ChatMapping.Opening.Failed(e.message ?: "This chat could not be opened.")
            }
        }
    }

    /**
     * Home is on screen again, so a cold start opens there and not in the chat that was left. Another tab
     * keeps the chat open under Chats, and there is nothing to forget before this app opened one: the
     * chat of the last time may still be on its way back.
     */
    fun leftForHome() {
        if (!placeKept) return
        placeKept = false
        viewModelScope.launch { keepPlace { it.copy(chatId = null) } }
    }

    private suspend fun keepPlace(edit: (LastPlace) -> LastPlace) {
        try {
            lastPlace.change(edit)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // Only the next cold start misses it.
        }
    }

    /**
     * [chat] is left. The words typed for its questions, but not sent, are its draft again, and the cards keep
     * only the picks. So no card of another chat has such words: all there are belong to [chat].
     */
    /** What is still being added was for the draft that goes now. */
    private fun leavePicks() {
        if (local.value.assist.adding.isNotEmpty()) _nav.tryEmit(ChatNav.Say(PICK_LEFT))
    }

    private fun leaveQuestion(chat: String) {
        for (question in local.value.questions.values) {
            val words = question.ownWords()
            if (question.submitting || words.isBlank || outbox?.giveBack(chat, Outbox.answerTo(question.requestId), words) != true) continue
            local.update { it.copy(questions = it.questions.with(question.withoutOwnWords())) }
        }
    }

    /** On the disk is what [question] holds of its person's own words, for the moment the app ends. */
    private fun keepAnswer(ws: HostWorkspace, id: SessionId, question: AgentQuestion) =
        outbox?.answer(ws, id, question.requestId, question.ownWords()) ?: Unit

    /**
     * Moves to [forward], the session this chat continues in. Skips a session already followed (a
     * cycle) and stops after [SwitchChain.MAX_HOPS].
     */
    private fun follow(forward: SessionId) {
        if (followed.size > SwitchChain.MAX_HOPS || !followed.add(forward.value)) return
        open(forward.value, continuing = true)
    }

    /**
     * Shows the unsent message of [key], the chat on screen, and keeps it from here on. What waits
     * under the names the chat had before ([earlier]) moves there, also when one turns up later.
     */
    private suspend fun holdDraft(key: DraftKey, earlier: Flow<List<DraftKey>>) {
        if (drafts == null) return
        local.value.stay.isOf(key)
        earlier.distinctUntilChanged().collect { names ->
            // A chat that goes on under a new id kept what is on screen under the old one until now.
            val own = drafts.move((names + listOfNotNull(local.value.draftOf)).distinct() - key, key)
            local.update { l ->
                when {
                    own.isBlank -> l
                    l.draftOf == null -> l.withOwn(own.backBefore(l.own))
                    else -> l.withOwn(own)
                }.copy(draftOf = key)
            }
        }
    }

    /** What the drafts of the chat [id] were kept under before: the sessions it goes on from, and its start. */
    private fun earlierNames(ws: HostWorkspace, id: String): Flow<List<DraftKey>> = ws.chats.map { chats ->
        val sessions = chats.firstOrNull { it.id.value == id }?.chainIds.orEmpty()
        listOfNotNull(starts.value.startOf(id)?.draftKey) + sessions.map { DraftKey.Chat(ws.hostId, it.value) }
    }

    /** Reload: drop the transcript and open it from the host again. */
    fun reload() {
        val id = chatId.value ?: return
        sessions.workspace.value?.closeTranscript(SessionId(id), keep = false)
        chatId.value = null
        show(id)
    }

    fun onTranscript(event: TranscriptEvent) {
        when (event) {
            is TranscriptEvent.Copy -> _nav.tryEmit(ChatNav.Copy(event.text))
            is TranscriptEvent.Edit -> {
                val prompt = prompts().lastOrNull { (it.turnId?.value ?: it.key) == event.messageId }
                val draft = ComposerDraft.fromDisplay(event.text)
                leavePicks()
                local.update { it.edit(if (prompt == null) draft else draft.with(prompt)) }
            }
            is TranscriptEvent.Retry -> retryLastTurn()
            TranscriptEvent.LoadOlder -> loadOlder()
            is TranscriptEvent.OpenExternalLink -> _nav.tryEmit(ChatNav.OpenUrl(event.url))
            TranscriptEvent.RetryRestore -> reload()
            TranscriptEvent.CloseChat -> _nav.tryEmit(ChatNav.CloseChat)
            is TranscriptEvent.Share -> _nav.tryEmit(ChatNav.Share(event.text))
            is TranscriptEvent.NewChat -> _nav.tryEmit(ChatNav.NewChat(event.draft))
            is TranscriptEvent.SaveMedia -> _nav.tryEmit(ChatNav.SaveMedia(event.item))
            is TranscriptEvent.ShareMedia -> _nav.tryEmit(ChatNav.ShareMedia(event.item))
            is TranscriptEvent.OpenFilePath -> {
                val id = chatId.value ?: return
                val cwd = sessions.workspace.value?.chats?.value?.firstOrNull { it.id.value == id }?.cwd.orEmpty()
                _nav.tryEmit(ChatNav.OpenFile(WorkMapping.resolveFilePath(event.path, cwd), event.line))
            }
            // Notes are off in this client (`notesEnabled`).
            TranscriptEvent.ReachedLiveEdge, is TranscriptEvent.SaveToNotes -> Unit
        }
    }

    /** The work surface's taps; [subagentId] is set on a subagent's screen. */
    fun onWork(event: WorkEvent, subagentId: String? = null) {
        when (event) {
            is WorkEvent.StopSubagent -> stopSubagent(event.toolCallId)
            is WorkEvent.OpenChangedFile -> {
                val id = chatId.value ?: return
                // An edit step names the file as the agent wrote it; the diff screen keys on the resolved path.
                val cwd = sessions.workspace.value?.chats?.value?.firstOrNull { it.id.value == id }?.cwd.orEmpty()
                val path = WorkMapping.resolveFilePath(event.path, cwd)
                markSeen(path)
                _nav.tryEmit(ChatNav.OpenDiff(id, path, subagentId))
            }
            is WorkEvent.OpenSubagent -> chatId.value?.let { _nav.tryEmit(ChatNav.OpenSubagent(it, event.toolCallId)) }
            // A subagent's screen cannot send (`canReply` is false there), so these come from the chat.
            WorkEvent.RetryTurn -> if (subagentId == null) retryLastTurn()
            is WorkEvent.AskToFix -> if (subagentId == null) {
                val ws = sessions.workspace.value ?: return
                val id = chatId.value?.let(::SessionId) ?: return
                sendText(ws, id, event.text)
            }
            WorkEvent.OpenGit -> _nav.tryEmit(ChatNav.OpenGit)
            WorkEvent.DiscardAll -> if (subagentId == null) discardAll()
            // This client has no editor (`canOpenFiles` is false);
            // the screen opens its own Work sheet.
            is WorkEvent.OpenFile, is WorkEvent.OpenWork -> Unit
        }
    }

    /** The user opened [path]'s diff: its blue dot goes until the file changes again. */
    fun markSeen(path: String) {
        val id = chatId.value ?: return
        val file = work.value.changes.files.firstOrNull { it.path == path } ?: return
        workLocal.update { local ->
            val chat = local.seen[id].orEmpty() + (path to WorkMapping.fileStamp(file))
            local.copy(seen = local.seen + (id to chat))
        }
    }

    /**
     * `useStopSubagent`: ask the host to stop one subagent by its record id. The agent confirms by
     * ending the record, which moves the row off running; an unconfirmed stop frees the button
     * after [STOP_CONFIRM_TIMEOUT_MS].
     */
    private fun stopSubagent(toolCallId: String) {
        val ws = sessions.workspace.value ?: return
        val id = chatId.value?.let(::SessionId) ?: return
        val card = transcriptModel()?.items
            ?.firstOrNull { it is TranscriptItem.ToolCall && it.toolCallId == toolCallId } as? TranscriptItem.ToolCall ?: return
        val subagentId = WorkMapping.subagentId(card.meta) ?: return
        val agent = ws.agentFor(id) ?: return
        if (toolCallId in workLocal.value.stopping) return
        workLocal.update { it.copy(stopping = it.stopping + toolCallId) }
        viewModelScope.launch {
            val result = ws.stopSubagent(id, agent, subagentId)
            if (result is SubagentStopResult.Sent) delay(STOP_CONFIRM_TIMEOUT_MS)
            if (result is SubagentStopResult.Failed) {
                local.update { it.copy(localError = result.message ?: STOP_FAILED, localErrorTitle = STOP_FAILED) }
            }
            workLocal.update { it.copy(stopping = it.stopping - toolCallId) }
        }
    }

    /**
     * "Discard all" (`ChangesPanel.tsx` `discardAll`, `git-status-store.ts` `discardFiles`): revert
     * each listed file in the repository root, one `POST /git/discard` at a time, then read git
     * again. Refused while the turn runs. The first failure stops the run and shows its message.
     */
    private fun discardAll() {
        val api = sessions.workspace.value?.files ?: return
        val root = (git.changes.value as? GitChanges.Ready)?.root ?: return
        val changes = work.value.changes
        if (!changes.canDiscard || changes.turnActive || workLocal.value.discard.running) return
        val paths = changes.files.mapNotNull { FilesMapping.gitPath(root, it.path) }
        if (paths.isEmpty()) return
        workLocal.update { it.copy(discard = DiscardState(running = true)) }
        viewModelScope.launch {
            var error: String? = null
            for (path in paths) {
                val result = api.discard(root, path)
                if (result is WorkspaceResult.Failed) {
                    error = result.message.ifBlank { DISCARD_FAILED }
                    break
                }
            }
            git.refresh()
            workLocal.update { it.copy(discard = DiscardState(error = error)) }
        }
    }

    fun onComposer(event: ComposerEvent) {
        // The first tap took the draft; the state behind a second one can still show it.
        if ((event == ComposerEvent.Send || event == ComposerEvent.Steer) && (local.value.draft.isBlank || local.value.assist.adding.isNotEmpty() || chatId.value in local.value.answering)) return
        if (event is ComposerEvent.Spoken) return onSpoken(event)
        if (event is ComposerEvent.Assist) {
            assistSource.onEvent(event.event)
            (event.event as? AssistEvent.Connectors)?.let { onConnectors(it.event) }
            (event.event as? AssistEvent.Left)?.let { if (it.pick in local.value.assist.adding) leavePicks() }
        }
        val shown = composer.value
        // Another picker takes a moment to make, and a second tap can come in it: what this composer holds is ahead of [composer] then.
        val current = local.value.let { l ->
            shown.copy(
                draft = l.draft,
                sheet = l.sheet,
                question = shown.question?.let { l.questions[it.requestId] ?: it },
                picker = shown.picker.copy(sheetOpen = l.pickerOpen, path = l.pickerPath, query = l.pickerQuery),
                assist = shown.assist.copy(local = l.assist),
            )
        }
        if (event == ComposerEvent.DismissError && (current.notice as? ComposerNotice.TurnError)?.title == TURN_NOT_STOPPED) {
            return local.update { it.copy(notStopped = it.notStopped - chatId.value.orEmpty()) }
        }
        val next = current.reduce(event)
        val editEnds = event == ComposerEvent.CancelEdit || event is ComposerEvent.EditQueued
        if (editEnds && local.value.editing) leavePicks()
        local.update { l ->
            l.copy(
                draft = next.draft.copy(meant = event is ComposerEvent.EditQueued || l.draft.meant && !next.draft.isBlank),
                sheet = next.sheet,
                pickerOpen = next.picker.sheetOpen,
                pickerPath = next.picker.path,
                pickerQuery = next.picker.query,
                dismissedError = if (event == ComposerEvent.DismissError) (current.notice as? ComposerNotice.TurnError)?.message else l.dismissedError,
                openError = when (event) {
                    ComposerEvent.ToggleErrorDetails -> (next.notice as? ComposerNotice.TurnError)?.takeIf { it.detailsOpen }?.message
                    ComposerEvent.DismissError, ComposerEvent.RetryTurn -> null
                    else -> l.openError
                },
                localError = if (event == ComposerEvent.DismissError) null else l.localError,
                questions = l.questions.with(next.question),
                elicitation = next.elicitation ?: l.elicitation,
                install = next.install ?: l.install,
                installGone = l.installGone?.takeIf { event != ComposerEvent.CloseOutcome(it.requestId) },
                // How it ended can still come after "Already answered" was put away.
                installsSeen = if (event is ComposerEvent.CloseOutcome && current.installOutcome != l.installGone) l.installsSeen + event.requestId else l.installsSeen,
                assist = next.assist.local,
            ).let { if (editEnds) it.editEnded() else it }
        }
        val ws = sessions.workspace.value ?: return
        val id = chatId.value?.let(::SessionId) ?: return
        when (event) {
            ComposerEvent.Send, ComposerEvent.Steer -> {
                val steer = event == ComposerEvent.Steer
                // A question that shows and takes free text: the draft is the answer in your own words (v2 `D2`).
                val ownWords = current.question?.takeIf { !local.value.draft.meant && current.permission == null && current.draft.attachments.isEmpty() }?.answerInOwnWords(current.draft.readableText())
                when {
                    ownWords != null -> {
                        keepAnswer(ws, id, ownWords.question)
                        leaveComposer(ws, id, current.draft)
                        if (ownWords.submit) {
                            onQuestion(ws, id, ownWords.question, QuestionEvent.Submit, typed = current.draft)
                        } else {
                            local.update { it.copy(questions = it.questions.with(ownWords.question)) }
                        }
                    }
                    // A request that waits is answered with its buttons then.
                    local.value.draft.meant -> sendComposed(ws, id, current.draft.prompt(current.assist.skills), restore = current.draft, steer)
                    else -> sendInstead(ws, id, current, steer)
                }
            }
            ComposerEvent.Stop -> stop(ws, id)
            ComposerEvent.Compact -> sendText(ws, id, "/$COMPACT_COMMAND")
            // Steer it into the turn. An agent that takes no steering is stopped instead, with this prompt at the
            // head of the queue, which goes out when the turn ends (`onSendNow`, `PromptQueuePanel.tsx`).
            is ComposerEvent.SendQueuedNow -> {
                val queued = ws.prompt(id).value.queued.firstOrNull { it.id == event.id } ?: return
                if (current.canSteer) {
                    ws.steerQueued(id, queued.id)
                } else if (current.busy) {
                    ws.moveQueued(id, queued.id, 0)
                    stop(ws, id)
                } else if (!current.sending) {
                    ws.cancelQueued(id, queued.id)
                    send(ws, id, OutgoingPrompt(queued.text, queued.blocks), restore = queued.draft(), turnId = TurnId(queued.id))
                }
            }
            is ComposerEvent.MoveQueued -> ws.moveQueued(id, event.id, event.to)
            is ComposerEvent.EditQueued -> {
                // The field owns the words before the queue lets go of them.
                keepOwn()
                outbox?.returned(event.id)
                unqueue(ws, id, event.id)
            }
            ComposerEvent.SendHeld -> viewModelScope.launch { sendHeld(ws, id, answered(ws, id)) }
            is ComposerEvent.RemoveQueued -> unqueue(ws, id, event.id)
            is ComposerEvent.RespondPermission -> if (event.requestId !in local.value.permissionsSent) onPermission(ws, id, event)
            is ComposerEvent.Question -> onQuestion(ws, id, next.question ?: return, event.event)
            is ComposerEvent.Elicitation -> onElicitation(ws, id, next.elicitation ?: return, event.event)
            is ComposerEvent.Install -> if (current.install?.step == null) next.install?.let { onInstall(ws, id, it) }
            ComposerEvent.AskToMakeChanges -> sessions.activeHostId.value?.let(sessions::askToMakeChanges)
            ComposerEvent.RetryTurn -> when {
                local.value.localError == null -> retryLastTurn()
                // The message that did not go out is back in the draft, so that is what Retry sends.
                !current.draft.isBlank -> onComposer(ComposerEvent.Send)
                else -> resume(ws, id)
            }
            ComposerEvent.ResumeChat -> resume(ws, id)
            ComposerEvent.GoOn -> viewModelScope.launch { goOn(ws, id) }
            ComposerEvent.NewChat -> _nav.tryEmit(ChatNav.NewChat())
            is ComposerEvent.Picker -> onPicker(ws, id, event.event, opens = next.picker.sheetOpen && !current.picker.sheetOpen)
            else -> Unit
        }
    }

    /** The field takes the words at its cursor while it still has the draft they were spoken for, else that draft does on the disk, at its end. */
    private fun onSpoken(event: ComposerEvent.Spoken) {
        val now = local.value
        val stay = event.stay as? DraftStay ?: now.stay
        val key = stay.key
        if (stay === now.stay && (key == null || now.draftOf != null)) {
            local.update { it.showing(it.draft.insertDictation(event.words)) }
            keepOwn()
        } else if (key != null) {
            drafts?.spoken(key, event.words, stay.host)
        }
    }

    /**
     * Send. Words typed under a request answer it with no first, so the agent does not wait on, and then go out
     * the way every message does, or into the turn with [steer]. A question with choices only keeps waiting: the
     * message is no answer to it.
     */
    private fun sendInstead(ws: HostWorkspace, id: SessionId, current: ComposerUiState, steer: Boolean) {
        if (current.permission?.sent != null) return
        val composed = current.draft.prompt(current.assist.skills)
        val refuse = refusal(ws, id, current)
        if (refuse == null || composed !is ComposeResult.Ready) return sendComposed(ws, id, composed, restore = current.draft, steer)
        val stay = local.value.stay
        local.update { it.answersAgain().copy(answering = it.answering + id.value) }
        viewModelScope.launch {
            val refusal = refuse()
            local.update { it.copy(answering = it.answering - id.value) }
            // A chat that was left kept them as its draft, but not the sent message that was being edited.
            var draft = current.draft.takeIf { local.value.stay !== stay && refusal != Refusal.Taken }
            if (draft != null && drafts != null) {
                if (current.editing) drafts.giveBack(DraftKey.Chat(ws.hostId, id.value), draft)
                draft = null
            }
            when (refusal) {
                Refusal.Taken -> sendComposed(ws, id, composed, restore = current.draft, steer)
                Refusal.TooLate -> giveBack(id.value, Returned(ANSWERED_ELSEWHERE, "$ANSWERED_ELSEWHERE_WHY $WORDS_NOT_SENT", draft))
                Refusal.Failed -> giveBack(id.value, Returned(SEND_FAILED, QUESTION_FAILED, draft))
            }
        }
    }

    /** A no before the reader's own words. [TooLate] may have been a yes from somewhere else, so the words stay here. */
    private enum class Refusal { Taken, TooLate, Failed }

    /** Says no to the request that shows. Null when there is none to refuse. */
    private fun refusal(ws: HostWorkspace, id: SessionId, current: ComposerUiState): (suspend () -> Refusal)? {
        val permission = current.permission
        val form = current.elicitation
        val install = current.install
        return when {
            permission != null -> suspend {
                // No for good is a choice of its own: without a no for this once, the request is cancelled.
                val option = permission.options.firstOrNull { it.kind == PermissionKind.RejectOnce }?.optionId
                when (answerPermission(ws, id, permission.requestId, option)) {
                    PermissionResult.Answered -> Refusal.Taken
                    PermissionResult.AlreadyResolved -> Refusal.TooLate
                    is PermissionResult.Failed -> Refusal.Failed
                }
            }
            current.question != null -> null
            form != null -> suspend {
                val card = transcriptModel()?.pendingElicitations?.firstOrNull { it.requestId == form.requestId }
                val agent = card?.agentId ?: ws.agentFor(id)
                val result = agent?.let { ws.respondElicitation(form.requestId, it, ElicitationReply.Decline) }
                if (result == null || result is ElicitationResult.Failed) Refusal.Failed else Refusal.Taken
            }
            install != null -> suspend {
                when (ws.answerInstall(install.card, InstallAnswer.Decline)) {
                    InstallAnswerResult.Sent -> Refusal.Taken
                    InstallAnswerResult.AlreadyAnswered -> Refusal.TooLate
                    else -> Refusal.Failed
                }
            }
            else -> null
        }
    }

    private fun onPermission(ws: HostWorkspace, id: SessionId, event: ComposerEvent.RespondPermission) {
        viewModelScope.launch {
            when (val result = answerPermission(ws, id, event.requestId, event.optionId)) {
                PermissionResult.Answered -> Unit
                PermissionResult.AlreadyResolved -> giveBack(id.value, Returned(ANSWERED_ELSEWHERE, ANSWERED_ELSEWHERE_WHY))
                is PermissionResult.Failed -> giveBack(id.value, Returned(QUESTION_FAILED, result.message ?: TRY_AGAIN))
            }
        }
    }

    /** Answers a permission request. Its buttons are off until the computer has it, also when the chat is left in between. */
    private suspend fun answerPermission(ws: HostWorkspace, id: SessionId, requestId: String, optionId: String?): PermissionResult {
        val card = transcriptModel()?.pendingPermissions?.firstOrNull { it.requestId == requestId }
        local.update { it.answersAgain().copy(permissionsSent = it.permissionsSent + (requestId to PermissionAnswer(optionId))) }
        val result = ws.answerPermission(requestId, card?.agentId ?: ws.agentFor(id), optionId)
        local.update { it.copy(permissionsSent = it.permissionsSent - requestId) }
        return result
    }

    /** Sends [ask]'s answer. The card changes or leaves by the computer's own event; without one it can be used again. */
    private fun onInstall(ws: HostWorkspace, id: SessionId, ask: InstallAsk) {
        val answer = ask.answer ?: return
        viewModelScope.launch {
            val result = ws.answerInstall(ask.card, answer)
            if (result == InstallAnswerResult.Sent) delay(INSTALL_WAIT_MS)
            if (id.value != chatId.value) {
                if (result == InstallAnswerResult.AlreadyAnswered) giveBack(id.value, Returned(ANSWERED_ELSEWHERE, ANSWERED_ELSEWHERE_WHY))
                return@launch
            }
            local.update { l ->
                val gone = if (result == InstallAnswerResult.AlreadyAnswered) ask.card.answeredElsewhere() else l.installGone
                val waits = transcriptModel()?.pendingInstalls.orEmpty().any { it.requestId == ask.requestId }
                val now = l.install
                val install = when {
                    now?.requestId != ask.requestId -> now
                    // Its secrets go with it.
                    !waits -> null
                    now.card == ask.card && now.step == ask.step -> now.copy(step = null, failure = result.problem(ask.computer))
                    else -> now
                }
                l.copy(install = install, installGone = gone)
            }
        }
    }

    /**
     * Submit sends every step's answers in one `answer_question`; Cancel sends none (`questions.rs`). When that
     * fails, [typed] is back in the field and not in the question, where nobody would see it. The question keeps
     * the words of its other steps while it is on the screen.
     */
    private fun onQuestion(ws: HostWorkspace, id: SessionId, question: AgentQuestion, event: QuestionEvent, typed: ComposerDraft? = null) {
        val values = when (event) {
            QuestionEvent.Submit -> question.steps.flatMap { it.answers() }
            QuestionEvent.Cancel -> null
            // A pick or a skip can take the place of words.
            else -> return if (question.submitting) Unit else keepAnswer(ws, id, question)
        }
        local.update { it.answersAgain().copy(questions = it.questions.with(question.copy(submitting = true))) }
        viewModelScope.launch {
            val asked = transcriptModel()?.pendingQuestions?.firstOrNull { it.questionId == question.requestId }
            val result = ws.answerQuestion(question.requestId, asked?.agentId ?: ws.agentFor(id), values)
            val card = (local.value.questions[question.requestId] ?: question).copy(submitting = false)
            val others = if (typed == null) card else card.reduce(QuestionEvent.OtherTextChanged(""))
            val all = others.ownWords().let { if (it.isBlank) typed else it.backBefore(typed ?: ComposerDraft()) }
            when (result) {
                is QuestionResult.Failed -> {
                    val shows = shows(id.value)
                    // A chat that was left has them all in its draft ([leaveQuestion]).
                    val left = if (shows) others else others.withoutOwnWords()
                    local.update { it.copy(questions = it.questions.with(left)) }
                    giveBack(id.value, Returned(QUESTION_FAILED, result.message ?: TRY_AGAIN, if (shows) typed else all), TurnId(Outbox.answerTo(question.requestId)))
                    if (shows) keepAnswer(ws, id, left)
                }
                QuestionResult.AlreadyResolved -> if (values == null) outbox?.done(Outbox.answerTo(question.requestId)) else tooLate(id.value, others, all)
                QuestionResult.Answered -> outbox?.done(Outbox.answerTo(question.requestId))
            }
        }
    }

    /** [question] of [chat] waits for no answer any more: its person's own [words] are the chat's draft, and one line says why. */
    private fun tooLate(chat: String, question: AgentQuestion, words: ComposerDraft?) {
        local.update { it.copy(questions = it.questions.with(question.withoutOwnWords())) }
        val why = if (words == null) ANSWERED_ELSEWHERE_WHY else "$ANSWERED_ELSEWHERE_WHY $WORDS_NOT_SENT"
        giveBack(chat, Returned(ANSWERED_ELSEWHERE, why, words, behind = true), TurnId(Outbox.answerTo(question.requestId)))
    }

    /** Watches the questions of the chat on screen: one can leave while its person still writes the answer. */
    private suspend fun followQuestions(models: Flow<TranscriptModel>) {
        val asked = HashSet<String>()
        models.collect { model ->
            val waiting = model.pendingQuestions.mapTo(HashSet()) { it.questionId }
            // Until the computer has said what waits, a question that is missing can still be there.
            if (!model.catchingUp && !model.fromCache) {
                for (gone in asked - waiting) {
                    asked -= gone
                    val question = local.value.questions[gone] ?: continue
                    val words = question.ownWords()
                    if (!question.submitting && !words.isBlank) tooLate(chatId.value ?: continue, question, words)
                }
            }
            asked += waiting
        }
    }

    /** Save accepts with the form's content and Skip declines (`respond_elicitation`, `web/ws/agents.rs`); Open shows the page. */
    private fun onElicitation(ws: HostWorkspace, id: SessionId, form: ElicitationForm, event: ElicitationEvent) {
        val reply = when (event) {
            ElicitationEvent.Save -> ElicitationReply.Accept(if (form.url != null) JsonObject(emptyMap()) else ChatMapping.elicitationContent(form))
            ElicitationEvent.Skip -> ElicitationReply.Decline
            is ElicitationEvent.OpenUrl -> {
                _nav.tryEmit(ChatNav.OpenUrl(event.url))
                return
            }
            else -> return
        }
        local.update { it.answersAgain().copy(elicitation = form.copy(submitting = true)) }
        viewModelScope.launch {
            val card = transcriptModel()?.pendingElicitations?.firstOrNull { it.requestId == form.requestId }
            val agent = card?.agentId ?: ws.agentFor(id)
            val result = agent?.let { ws.respondElicitation(form.requestId, it, reply) } ?: ElicitationResult.Failed(null, null)
            if (result is ElicitationResult.Failed) {
                local.update { l -> l.copy(elicitation = l.elicitation?.let { if (it.requestId == form.requestId) it.copy(submitting = false) else it }) }
                giveBack(id.value, Returned(QUESTION_FAILED, result.message ?: TRY_AGAIN))
            }
        }
    }

    /** The newest limit, not the one drawn: after a move that stopped half way it names that move's account first. */
    private suspend fun goOn(ws: HostWorkspace, id: SessionId) {
        val usage = inputs.first { it.id == id.value }.usage
        if (usage.restarting || ws.switchState(id).value is SwitchState.Running) return
        val limit = usage.limit ?: return
        val to = limit.alternatives.firstOrNull() ?: return
        local.update { it.copy(limitAnswer = null) }
        val answer = UsageWords(clock()).answer(ws.goOn(id, limit, to.id), limit, to)
        if (chatId.value == id.value) local.update { it.copy(limitAnswer = answer) }
    }

    /** [opens] is true for the tap that opened the sheet, on whichever of its pages. */
    private fun onPicker(ws: HostWorkspace, id: SessionId, event: ModelPickerEvent, opens: Boolean) {
        if (event is ModelPickerEvent.PickAgent) return onPickAgent(event.agentId)
        val config = configOf(ws, id)
        if (opens) {
            AccountProvider.forConfig(config)?.let { viewModelScope.launch { ws.loadAccounts(it) } }
            viewModelScope.launch {
                if (config != null) asks.soon(ws.hostId, chatOf(ws, id)?.agentConfigId.orEmpty()) { ws.loadCatalog(config) }
                askSettings(ws, id)
            }
        }
        if (event == ModelPickerEvent.AskSettings) {
            viewModelScope.launch { askSettings(ws, id) }
            return
        }
        if (event == ModelPickerEvent.OpenAgents || event == ModelPickerEvent.OpenAccounts) {
            _nav.tryEmit(if (event == ModelPickerEvent.OpenAgents) ChatNav.Agents else ChatNav.Accounts)
            return
        }
        val pick = when (event) {
            is ModelPickerEvent.SelectModel -> ControlPick.Model(event.modelId)
            is ModelPickerEvent.PickRecent -> {
                if (event.pick.agentId != config) return
                // One that was to take over does not any more: this is of the chat's own agent.
                ws.cancelSwitch(id)
                ControlPick.Model(event.pick.modelId)
            }
            is ModelPickerEvent.SetOption ->
                if (event.optionId == ChatMapping.MODE_OPTION_ID) {
                    ControlPick.Mode(event.value)
                } else {
                    ControlPick.Option(event.optionId, JsonPrimitive(event.value))
                }
            is ModelPickerEvent.ToggleOption -> ControlPick.Option(event.optionId, ws.controls(id).value.switched(event.optionId, event.checked) ?: return)
            else -> return
        }
        val uses = modelUses.uses.value
        val along = when (event) {
            is ModelPickerEvent.SelectModel -> uses.last(ws.hostId, config.orEmpty(), event.modelId)?.settings
            is ModelPickerEvent.PickRecent -> uses.settingsWith(ws.hostId, event.pick.agentId, event.pick.modelId, event.pick.effort?.name)
            else -> null
        }
        local.update { if (it.localErrorTitle in NOT_CHANGED) it.copy(localError = null) else it }
        viewModelScope.launch {
            val result = ws.pick(id, pick, along.orEmpty().map { (option, value) -> ControlPick.Option(option, value) })
            if (result is ControlResult.Failed) return@launch giveBack(id.value, Returned(notChanged(pick), result.message ?: TRY_AGAIN))
            if (pick is ControlPick.Model) askSettings(ws, id)
            if (pick !is ControlPick.Mode && result == ControlResult.Ok) remember(ws, id)
        }
    }

    private fun configOf(ws: HostWorkspace, id: SessionId): String? =
        chatOf(ws, id)?.agentConfigId?.let { key -> ws.agentEntries.value.firstOrNull { it.configId == key || it.id == key }?.configId ?: key }

    /** The next chat on this model starts with what this one shows. */
    private suspend fun remember(ws: HostWorkspace, id: SessionId) {
        val config = configOf(ws, id) ?: return
        ws.controls(id).value.use(ws.hostId, config, ws.agentCatalogs.value[config])?.let { modelUses.used(it) }
    }

    private suspend fun onRefusedSetting(ws: HostWorkspace, setting: RefusedSetting) {
        giveBack(setting.chatId.value, Returned(notChanged(setting.refused.pick), setting.refused.message))
        // Else the level it was refused comes along with the model again. One without an answer is still the one the reader likes.
        if (!setting.refused.byAgent) return
        configOf(ws, setting.chatId)?.let { modelUses.drop(setting.refused, ws.hostId, it, ws.controls(setting.chatId).value.currentModelId) }
        remember(ws, setting.chatId)
    }

    /** A chat whose agent does not run shows what its model can be set to once some agent said it. */
    private suspend fun askSettings(ws: HostWorkspace, id: SessionId) {
        val chat = chatOf(ws, id) ?: return
        ws.showKnown(chat)
        val controls = ws.controls(id).value.of(runs = ws.agentFor(id) != null)
        if (!controls.settingsUnknown) return
        val key = AskKey(ws.hostId, chat.agentConfigId.orEmpty(), controls.currentModelId ?: return)
        asks.ask(key) { ws.askSettings(chat, key.modelId.orEmpty()) }
    }

    /**
     * A tap on an agent of the open chat's sheet. Another Ready agent arms a switch for the next send;
     * the chat's own agent cancels an armed switch. A block refuses with the PWA's reason
     * (`armAgentSwitch`), on the page, so the sheet closes; one that clears on its own, like a running
     * turn, blocks the send instead.
     */
    fun onPickAgent(agentId: String) {
        val ws = sessions.workspace.value ?: return
        val id = chatId.value?.let(::SessionId) ?: return
        val picker = composer.value.picker
        if (agentId == picker.agentId) return ws.cancelSwitch(id)
        val agent = picker.agents.firstOrNull { it.id == agentId && it.group == AgentGroup.Ready } ?: return
        if (ws.switchState(id).value is SwitchState.Running) return
        val block = ws.armSwitch(id, SwitchTarget(agent.id, agent.name), gateInputs(ws, id)) ?: return
        local.update { it.copy(pickerOpen = false, pickerPath = emptyList(), localError = switchRefusal(block), localErrorTitle = SWITCH_REFUSED) }
    }

    /** What the switch gate reads, from the chat as it is now (`switchBlockedReason`'s inputs). */
    private fun gateInputs(ws: HostWorkspace, id: SessionId): SwitchGateInputs {
        val model = transcriptModel()
        val prompt = ws.prompt(id).value
        val chat = ws.chats.value.firstOrNull { it.id == id }
        val live = ws.agentFor(id)
        val subagents = model?.let { m -> WorkMapping.subagents(m, subagentCalls.of(m).orEmpty(), live != null, canControl = false, nowMs = clock()) }
        val commands = WorkMapping.backgroundCommandsFor(live, ws.backgroundCommands(id), model?.backgroundCommands)?.commands
        return SwitchGateInputs(
            turnRunning = prompt.running || chat?.busy == true || model?.busy == true || model?.openTurn != null,
            restoring = model == null || model.fromCache || opening.value != ChatMapping.Opening.Open,
            queued = prompt.queued.isNotEmpty() || id.value in reads.rows.value || heldBy(ws, id).isNotEmpty(),
            permission = model?.pendingPermissions?.isNotEmpty() == true,
            question = model?.pendingQuestions?.isNotEmpty() == true,
            backgroundSubagents = subagents?.any { it.status == SubagentStatus.Running } == true,
            backgroundCommands = commands?.any { it.state == BackgroundCommandState.Running } == true,
            moving = id in ws.movingChats.value,
            restarting = id in ws.restartingChats.value,
            switching = ws.switchState(id).value is SwitchState.Running,
        )
    }

    private fun onConnectors(event: ConnectorEvent) {
        if (event == ConnectorEvent.KeepChat) return local.update { it.copy(restartAsks = false) }
        if (event !is ConnectorEvent.RestartChat) return connectors?.onEvent(event) ?: Unit
        val ws = sessions.workspace.value ?: return
        val chat = chatId.value?.let { chatOf(ws, SessionId(it)) } ?: return
        val agentName = transcriptAgent(ws, chat.agentConfigId)?.name ?: "This agent"
        local.update { it.copy(restartAsks = false) }
        connectors?.restart(ws, chat, gateInputs(ws, chat.id), agentName, event.mayStopWork) {
            if (chatId.value == chat.id.value) local.update { it.copy(restartAsks = true) }
        }
    }

    /** A switch send or cancel came back. Its message moves to the session the chat continues in, or comes back. */
    private fun onSwitchOutcome(outcome: SwitchOutcome) {
        val id = outcome.chatId.value
        val send = pendings.value[id]
        // Cancelled sent nothing to the other agent, so a message on its way here is the chat's own.
        if (outcome !is SwitchOutcome.Cancelled) pendings.update { it - id }
        val refusal = switchFailure(outcome)
        when (outcome) {
            is SwitchOutcome.Switched -> {
                val next = outcome.to.value
                sessions.workspace.value?.let { ws -> startedWith(ws, ws.chats.value.firstOrNull { it.id == outcome.to }?.agentConfigId, outcome.connectors) }
                when {
                    refusal != null -> giveBack(next, Returned(SEND_FAILED, refusal, send?.restore), send?.turnId)
                    send != null -> {
                        sessions.workspace.value?.let { outbox?.moved(it, send.turnId.value, outcome.to, send.restore) }
                        pendings.update { it + (next to send.sentAt(clock())) }
                    }
                }
                if (!outcome.markerSaved && refusal == null) giveBack(next, Returned(SWITCH_SAVED_TITLE, MARKER_NOT_SAVED))
                if (id == chatId.value) {
                    follow(outcome.to)
                    _nav.tryEmit(ChatNav.Continue(next))
                }
            }
            else -> if (refusal != null) giveBack(id, Returned(SEND_FAILED, refusal, send?.restore), send?.turnId)
        }
    }

    /** Ends the turn that runs in [id], or says why it goes on. */
    private fun stop(ws: HostWorkspace, id: SessionId) {
        val atTap = runningTurn(ws.prompt(id).value, transcriptModel())
        local.update { it.copy(notStopped = it.notStopped - id.value) }
        viewModelScope.launch {
            val failed = ws.stop(id) as? StopResult.Failed ?: return@launch
            // The transcript may have come only after the tap.
            val turn = atTap ?: runningTurn(ws.prompt(id).value, transcriptModel().takeIf { id.value == chatId.value })
            local.update { it.copy(notStopped = it.notStopped + (id.value to NotStopped(turn, failed.message ?: TRY_AGAIN))) }
        }
    }

    /**
     * [back] for the composer of [id]: now when that chat is on screen, else when it opens. The words of the
     * message [sent] are the chat's draft on the disk before the [Outbox] lets go of them.
     */
    private fun giveBack(id: String, back: Returned, sent: TurnId? = null) {
        val words = back.draft
        if (sent != null && words != null && outbox != null) {
            val returns = back.copy(draft = words.copy(meant = back.title == SEND_FAILED))
            if (shows(id)) {
                local.update { it.with(returns) }
                keepOwn()
                return outbox.returned(sent.value)
            }
            if (outbox.giveBack(id, sent.value, words.copy(meant = back.title == SEND_FAILED), back.behind)) return giveBack(id, returns.copy(draft = null))
        }
        if (id == chatId.value) return local.update { it.with(back) }
        val before = returned[id]?.draft
        returned[id] = if (before == null) back else back.copy(draft = back.draft?.let(before::backBefore) ?: before)
    }

    /** The field on the screen is the one of the chat [id]. */
    private fun shows(id: String): Boolean =
        id == chatId.value && (outbox == null || (local.value.draftOf as? DraftKey.Chat)?.chatId == id)

    /** What the field holds is on its way to the disk, ahead of all that is asked for after it. */
    private fun keepOwn() = local.value.run { if (draftOf != null) drafts?.keep(draftOf, own) }

    /** Sends plain [text] (a retry, "ask to fix" or a card's button), which comes back into the composer if it does not go out. */
    private fun sendText(ws: HostWorkspace, id: SessionId, text: String) {
        sendComposed(ws, id, composePrompt(text), restore = ComposerDraft(text))
    }

    /** Sends what the composer made of a draft, or says why it cannot go; [restore] stays in the composer. */
    private fun sendComposed(ws: HostWorkspace, id: SessionId, composed: ComposeResult, restore: ComposerDraft, steer: Boolean = false) {
        when (composed) {
            ComposeResult.Empty -> Unit
            is ComposeResult.MissingSkill -> local.update { it.copy(localError = composed.message, localErrorTitle = SEND_FAILED) }
            is ComposeResult.Ready -> send(ws, id, composed.prompt, restore, steer)
        }
    }

    /**
     * [sent] is on its way: the composer of [id] empties, except of what was typed since. Words that waited for a
     * request can go out after their chat was left; then they leave the draft it kept.
     */
    private fun leaveComposer(ws: HostWorkspace, id: SessionId, sent: ComposerDraft) {
        val key = DraftKey.Chat(ws.hostId, id.value)
        if (drafts != null && local.value.draftOf != key) viewModelScope.launch { if (drafts.load(key)?.sameAs(sent) == true) drafts.take(key) }
        if (id.value != chatId.value) return
        local.update {
            it.copy(
                // A resend leaves the draft being typed alone.
                draft = if (it.draft.sameAs(sent)) ComposerDraft() else it.draft,
                localError = null,
                dismissedError = null,
                localErrorTitle = SEND_FAILED,
            ).editEnded()
        }
    }

    /**
     * Sends [prompt]; when it does not go out, [restore] comes back into the composer. It shows from
     * here on: as its bubble ([PendingSend]), or in a busy chat as the last row of the queue. An armed
     * switch takes the send, and a running one or a message still on its way ignores it. The chats it
     * names are read before it goes. With [steer] it goes into the running turn. From here on [outbox] has its words.
     */
    private fun send(ws: HostWorkspace, id: SessionId, prompt: OutgoingPrompt, restore: ComposerDraft, steer: Boolean = false, turnId: TurnId = PendingSend.newTurn()) {
        val switch = ws.switchState(id).value
        val busy = isBusy(ws, id)
        if (switch is SwitchState.Running || (pendings.value[id.value] != null && (!busy || switch != SwitchState.Idle))) return
        refused.remove(id.value)
        val gate = switch.armedTarget?.let { gateInputs(ws, id) }
        val message = Message(turnId, prompt, restore, gate, steer)
        val queued = busy && gate == null
        outbox?.put(ws, id, turnId.value, restore, queued, runningTurn(ws.prompt(id).value, transcriptModel().takeIf { id.value == chatId.value }).takeIf { busy })
        leaveComposer(ws, id, restore)
        if (prompt.chatsToRead.isEmpty()) return handOver(ws, id, message)
        if (!queued) showPending(id, message, PendingSend.Stage.Reading)
        reads.start(ws, id, message.turnId, prompt, queued) { handOver(ws, id, message.copy(prompt = it)) }
    }

    /** A message from Send on. */
    private data class Message(
        val turnId: TurnId,
        val prompt: OutgoingPrompt,
        val restore: ComposerDraft,
        /** Set when a switch was to take it: what its chat did then. */
        val gate: SwitchGateInputs?,
        /** It is for the turn that runs. */
        val steer: Boolean,
    )

    /**
     * [message], complete, leaves this phone. A read can come before, so who gets it is decided here:
     * the switch when it is still armed, else the agent the chat has now, started when there is none.
     */
    private fun handOver(ws: HostWorkspace, id: SessionId, message: Message) {
        val gate = message.gate
        val target = ws.switchState(id).value.armedTarget
        if (gate != null && target != null) {
            // The new agent starts, not the chat's own: reopening that one would be for nothing
            // (`slices/prompt.ts` `sendPrompt` intercepting a send while `switching`).
            showPending(id, message, PendingSend.Stage.Starting(transcriptAgent(ws, target.configId)))
            outbox?.switches(message.turnId.value)
            return ws.runSwitch(id, message.prompt, gateAtHandOver(ws, id, gate), message.turnId)
        }
        if (sendable(ws, id).isEmpty()) ws.readyAgent(id)?.let { return submit(ws, id, it, message) }
        showPending(id, message, PendingSend.Stage.Starting(transcriptAgent(ws, chatOf(ws, id)?.agentConfigId)))
        viewModelScope.launch {
            val agent = ensureAgent(ws, id, message.turnId, message.restore) ?: return@launch
            val first = sendable(ws, id)
            if (first.isEmpty()) return@launch submit(ws, id, agent, message)
            // What was typed first goes first.
            sendHeld(ws, id, first)
            submit(ws, id, ensureAgent(ws, id, message.turnId, message.restore) ?: return@launch, message)
        }
    }

    private fun heldBy(ws: HostWorkspace, id: SessionId): List<Outbox.Message> = outbox?.heldBy(ws, id).orEmpty()

    /** What goes out ahead of the next message of [id]: what waits there and is not at the computer. One it can have goes only when its person says so. */
    private fun sendable(ws: HostWorkspace, id: SessionId): List<Outbox.Message> = answered(ws, id).filter { it.wait == Outbox.Wait.Person }

    /** What waits in [id], once the computer has been asked about all of it. */
    private fun answered(ws: HostWorkspace, id: SessionId): List<Outbox.Message> =
        heldBy(ws, id).takeIf { held -> held.none { it.wait == Outbox.Wait.Computer } }.orEmpty()

    /** Sends [messages], which wait in [id], in their order. */
    private suspend fun sendHeld(ws: HostWorkspace, id: SessionId, messages: List<Outbox.Message>) {
        for (message in messages) {
            val prompt = message.prompt
            if (prompt == null) {
                giveBack(id.value, Returned(SEND_FAILED, "It names a skill that is gone.", message.draft), TurnId(message.id))
                continue
            }
            val whole = ws.withMentionedChats(prompt, compute)
            // Asked for each one: something can be picked for the chat while the chats it names are read.
            val agent = ensureAgent(ws, id, turnId = null, restore = null) ?: return
            if (outbox?.release(ws, id, message.id) == true) submit(ws, id, agent, Message(TurnId(message.id), whole, message.draft, gate = null, steer = false))
        }
    }

    /** [sent], as far as it still holds: the rest of it can only be read while the chat is on screen. */
    private fun gateAtHandOver(ws: HostWorkspace, id: SessionId, sent: SwitchGateInputs): SwitchGateInputs =
        if (id.value == chatId.value && opening.value == ChatMapping.Opening.Open) {
            gateInputs(ws, id)
        } else {
            sent.copy(
                turnRunning = isBusy(ws, id),
                queued = ws.prompt(id).value.queued.isNotEmpty() || id.value in reads.rows.value || heldBy(ws, id).isNotEmpty(),
                moving = id in ws.movingChats.value,
                restarting = id in ws.restartingChats.value,
            )
        }

    private fun isBusy(ws: HostWorkspace, id: SessionId): Boolean = ws.prompt(id).value.running || chatOf(ws, id)?.busy == true

    /** The bubble of [message] in [stage]; another message's, already on its way, stays. */
    private fun showPending(id: SessionId, message: Message, stage: PendingSend.Stage) = pendings.update {
        val there = it[id.value]
        if (there != null && there.turnId != message.turnId) it else it + (id.value to message.prompt.pending(message.turnId, message.restore, stage))
    }

    /** The user took the queued [queuedId] back, also one that is not in the computer's queue yet. */
    private fun unqueue(ws: HostWorkspace, id: SessionId, queuedId: String) {
        reads.cancel(id, queuedId)
        ws.cancelQueued(id, queuedId)
        outbox?.done(queuedId)
    }

    private fun submit(ws: HostWorkspace, id: SessionId, agent: AgentId, message: Message) {
        val (turnId, prompt, restore) = message
        // Null when no turn runs any more: then it is a normal message.
        val steering = if (message.steer && ws.switchState(id).value == SwitchState.Idle) ws.steer(id, agent, prompt.text, prompt.blocks, turnId) else null
        when (val result = steering ?: ws.submit(id, agent, prompt.text, prompt.blocks, turnId)) {
            is SubmitResult.Sent -> pendings.update { it + (id.value to prompt.pending(turnId, restore, PendingSend.Stage.Sent(clock()))) }
            is SubmitResult.Queued, is SubmitResult.Steering -> dropPending(id, turnId)
            is SubmitResult.Rejected -> notSent(id, turnId, result.message ?: "The message was not sent.", restore)
        }
    }

    /** The bubble of [turnId] goes; an earlier message's, still waiting for its echo, stays. */
    private fun dropPending(id: SessionId, turnId: TurnId?) =
        pendings.update { if (it[id.value]?.turnId == turnId) it - id.value else it }

    /** The message [turnId] did not go out: its bubble goes and [restore] comes back. */
    private fun notSent(id: SessionId, turnId: TurnId?, message: String, restore: ComposerDraft?) {
        dropPending(id, turnId)
        giveBack(id.value, Returned(SEND_FAILED, message, restore), turnId)
    }

    /**
     * The chat's live agent, reopening the chat first when no agent owns it (W2 `openChat`). Null
     * when it cannot be had: the composer then says why, with [restore], the message [turnId], back in it.
     */
    private suspend fun ensureAgent(ws: HostWorkspace, id: SessionId, turnId: TurnId?, restore: ComposerDraft?): AgentId? {
        ws.readyAgent(id)?.let { return it }
        val chat = chatOf(ws, id)
        val failure = when (val result = chat?.let { ws.reopen(it) }) {
            null -> "This chat is not on the computer any more."
            is ReopenResult.AlreadyLive -> return result.agentId
            is ReopenResult.Reopened -> return result.agentId.also { startedWith(ws, chat?.agentConfigId, result.connectors) }
            is ReopenResult.ReadOnly -> READ_ONLY
            is ReopenResult.Failed -> {
                result.reopened?.let { startedWith(ws, chat?.agentConfigId, it.connectors) }
                result.message ?: "This chat could not be resumed."
            }
        }
        notSent(id, turnId, failure, restore)
        return null
    }

    /** Brings the chat's agent back with nothing to send. On the card of a limit the message that ran into it can then go again. */
    private fun resume(ws: HostWorkspace, id: SessionId) {
        val asked = local.value.limitAnswer?.takeIf { it.way == LimitWay.Reopen }
        val opening = asked?.copy(text = "Opening the chat…")
        local.update { it.copy(localError = null, dismissedError = refused[id.value], limitAnswer = opening) }
        viewModelScope.launch {
            val opened = ensureAgent(ws, id, turnId = null, restore = null) != null
            val answer = if (opened) asked?.copy(text = "The chat is open. Try again to go on.", way = LimitWay.Retry) else asked
            local.update { if (it.limitAnswer == opening) it.copy(limitAnswer = answer) else it }
        }
    }

    private fun chatOf(ws: HostWorkspace, id: SessionId): ChatSummary? = ws.chats.value.firstOrNull { it.id == id }

    private fun retryLastTurn() {
        val ws = sessions.workspace.value ?: return
        val id = chatId.value?.let(::SessionId) ?: return
        val prompt = prompts().lastOrNull { !it.spliced && !it.steered } ?: return
        val skills = assistSource.menus.value.skills.skills.associate { it.name to it.path } + prompt.skillPaths
        sendComposed(ws, id, resendPrompt(prompt.blocks, skills), restore = ComposerDraft.fromDisplay(prompt.text).with(prompt))
    }

    private fun prompts(): List<TranscriptItem.UserMessage> = transcriptModel()?.items.orEmpty().filterIsInstance<TranscriptItem.UserMessage>()

    private fun loadOlder() {
        val ws = sessions.workspace.value ?: return
        val id = chatId.value?.let(::SessionId) ?: return
        if (older.value == OlderHistoryPhase.Loading) return
        older.value = OlderHistoryPhase.Loading
        viewModelScope.launch {
            older.value = when (ws.loadOlder(id)) {
                is OlderResult.Failed -> OlderHistoryPhase.Error
                else -> OlderHistoryPhase.Idle
            }
        }
    }

    private fun transcriptModel(): TranscriptModel? = modelSource.value?.value

    /** The session the chat list's row for [id] stands for: [id] itself unless it switched agents. */
    private fun newestOf(id: String): String = newerOf(sessions.workspace.value?.chats?.value.orEmpty(), id) ?: id

    /**
     * The newer session [id] continues in, by the list's fold of the host's `continuedFrom` edges.
     * The edge, not the old session's switch marker (`resolveSwitchRedirect`), decides: a marker
     * can outlive its target, or name one the host never linked back, and following it would hide
     * a transcript that is still readable here.
     */
    private fun newerOf(chats: List<ChatSummary>, id: String): String? =
        chats.firstOrNull { row -> row.id.value != id && row.chainIds.any { it.value == id } }?.id?.value

    /** Agent names by stored config id and catalog id, for the switch divider. */
    private fun agentNames(entries: List<ComposerAgentEntry>): Map<String, String> =
        entries.flatMap { listOf(it.configId to it.name, it.id to it.name) }.toMap()

    /** The chat's agent as the picker lists it. */
    private fun agentEntry(i: ChatInputs): ComposerAgentEntry? =
        i.chat?.agentConfigId?.let { key -> i.entries.firstOrNull { it.configId == key || it.id == key } }

    private fun transcriptAgent(entry: ComposerAgentEntry) = TranscriptAgent(entry.name, ChatMapping.logo(entry))

    private fun transcriptAgent(ws: HostWorkspace, configId: String?): TranscriptAgent? =
        configId?.let { key -> ws.agentEntries.value.firstOrNull { it.configId == key || it.id == key } }?.let(::transcriptAgent)

    /** The chat's folder for `@` and its project for skills (`ChatInputBar.tsx` `rootPath: session.cwd`). */
    private fun assistTarget(i: ChatInputs): AssistTarget {
        val projectPath = projectOf(i)?.path
        val cwd = i.chat?.cwd?.takeIf { it.isNotBlank() }
        return AssistTarget(i.workspace, searchRoot = cwd ?: projectPath, skillsRoot = projectPath ?: cwd, chatId = i.id, agent = agentEntry(i))
    }

    private fun projectOf(i: ChatInputs) = i.chat?.projectId?.let { pid -> i.projects.projects.firstOrNull { it.id == pid } }

    private fun limitOf(i: ChatInputs, l: ComposerLocal, words: UsageWords, agentName: String): ComposerNotice.Limit? {
        if (i.pending != null) return null
        val model = i.model
        val usage = i.usage
        return words.limit(
            limit = usage.limit,
            error = model?.lastError?.takeIf { model.runState == RunState.Failed },
            agentName = agentName,
            movingTo = usage.movingTo?.let { to -> (usage.accounts as? AccountsState.Loaded)?.value?.find(to)?.name ?: "the other account" },
            busy = usage.restarting || i.switch is SwitchState.Running,
            answer = l.limitAnswer,
        )
    }

    private fun turnNotice(i: ChatInputs, l: ComposerLocal, words: UsageWords, agentName: String): ComposerNotice? =
        limitOf(i, l, words, agentName)
            ?: ChatMapping.notice(i.model, i.prompt)?.takeIf { i.pending == null && (it as? ComposerNotice.TurnError)?.message != l.dismissedError }

    /** The card over the field speaks of the last turn: it stopped at a limit, or it failed. Not one of a message that was refused. */
    private fun cardOnTurn(i: ChatInputs, l: ComposerLocal): Boolean {
        if (l.localError != null) return false
        val notice = turnNotice(i, l, UsageWords(clock()), agentName = "") ?: return false
        return notice is ComposerNotice.Limit || (i.model?.runState == RunState.Failed && i.model?.lastError != null)
    }

    private suspend fun composerOf(i: ChatInputs, l: ComposerLocal, view: LinkView, menus: AssistMenus, facts: ModelFacts): ComposerUiState {
        val link = view.link
        val chat = i.chat
        val entry = agentEntry(i)
        val agentKey = entry?.configId ?: chat?.agentConfigId ?: ""
        val agentName = entry?.name ?: "Agent"
        val computer = view.computer ?: SOME_COMPUTER
        val viewOnly = link is LinkState.Connected && !link.write
        // A view-only device cannot stop a turn: the button stays a disabled Send, not Stop.
        val busy = !viewOnly && (i.prompt.running || i.model?.busy == true || chat?.busy == true)
        val words = UsageWords(clock())
        val notStopped = i.id?.let(l.notStopped::get)?.takeIf { busy && it.turn == runningTurn(i.prompt, i.model) }
        val notice = (
            notStopped?.let { ComposerNotice.TurnError(message = it.why, title = TURN_NOT_STOPPED, canRetry = false) }
                ?: l.localError?.let { ComposerNotice.TurnError(message = it, title = l.localErrorTitle, canRetry = l.localErrorTitle !in NOTHING_TO_SEND_AGAIN) }
                ?: turnNotice(i, l, words, agentName)
            ).let { if (it is ComposerNotice.TurnError) it.copy(detailsOpen = it.message == l.openError) else it }
        val emptyChat = i.pending == null && i.model?.items?.none { it is TranscriptItem.UserMessage } != false
        val armed = i.switch.armedTarget
        // Until the host has the new chat there is no session to change.
        val starting = i.start?.id == i.id && i.id != null
        val asked = facts.asks.of(i.workspace?.hostId, chat?.agentConfigId.orEmpty(), i.controls.currentModelId)
        val runs = i.id?.let { i.workspace?.agentFor(SessionId(it)) } != null
        val source = PickerSource(
            agentKey, agentName, i.controls.of(runs), i.entries,
            catalog = facts.catalogs?.takeIf { it.first === i.workspace }?.second?.get(agentKey),
            hostId = i.workspace?.hostId,
            uses = facts.uses,
            recentOf = if (i.controls.modelChoices.isEmpty()) emptySet() else setOf(agentKey),
            // The agent of the chat says it when it is put on a model; without one a session in the project's folder does.
            canAsk = !viewOnly && (runs || i.workspace?.projects?.value?.projects?.any { it.id == chat?.projectId && it.path != null } == true),
        )
        val picker = pickers.of(source)
            // An agent that has the chat is on its way to the model, and then says it itself.
            .askingSettings(asked ?: Ask.Asking().takeIf { runs })
            .copy(enabled = !viewOnly && !starting, emptyChat = emptyChat, sheetOpen = l.pickerOpen, path = l.pickerPath, query = l.pickerQuery)
            .let { p ->
                if (armed == null) {
                    p
                } else {
                    val target = i.entries.firstOrNull { it.configId == armed.configId }
                    p.copy(label = "→ ${armed.name}", note = ARMED_HINT, agentLogo = target?.let(ChatMapping::logo) ?: p.agentLogo, armedId = armed.configId)
                }
            }
            .copy(account = words.use(i.usage.accounts, chat?.projectId, chat?.id, i.usage.runsOn), computer = view.computer)
        val permission = i.model?.pendingPermissions?.firstOrNull()?.let { ChatMapping.permission(it, agentName, entry?.templateId ?: agentKey).copy(sent = l.permissionsSent[it.requestId]) }
        val ended = i.model?.installEnded?.takeIf { it.requestId !in l.installsSeen }
        return ComposerUiState(
            draft = l.draft,
            stay = l.stay,
            picker = picker,
            enabled = !viewOnly,
            disabledPlaceholder = if (viewOnly) VIEW_ONLY else "Composer unavailable",
            busy = busy,
            sending = i.pending != null || i.switch is SwitchState.Running,
            answering = i.id in l.answering || permission?.sent != null,
            queue = ChatMapping.queue(i.prompt, i.reading, i.held),
            permission = permission,
            question = i.model?.pendingQuestions?.firstOrNull()?.let { card ->
                l.questions[card.questionId] ?: questionOf(card)
            },
            elicitation = i.model?.pendingElicitations?.firstOrNull()?.let { card ->
                l.elicitation?.takeIf { it.requestId == card.requestId } ?: ChatMapping.elicitation(card)
            },
            install = i.model?.pendingInstalls?.firstOrNull()?.let { card ->
                l.install?.takeIf { it.requestId == card.requestId }?.of(card) ?: InstallAsk(card, computer, agentName)
            },
            installOutcome = l.installGone?.takeIf { it.requestId != ended?.requestId } ?: ended?.words(),
            folder = chat?.cwd?.takeIf { it.isNotBlank() },
            project = projectOf(i)?.name.takeIf { chat?.quick != true },
            notice = notice,
            sheet = l.sheet,
            agentName = armed?.name ?: agentName,
            viewOnly = if (viewOnly) ChatMapping.viewOnly(view.changes, VIEW_ONLY_HOST) else null,
            editing = l.editing && !viewOnly,
            canSteer = i.canSteer && busy && i.switch == SwitchState.Idle,
            // How full this chat is and what its agent offers say nothing about the agent the next message goes to.
            context = if (armed == null) contextMeter(i.model) else null,
            assist = ComposerAssist(
                projectName = projectOf(i)?.name ?: chat?.cwd?.trimEnd('/')?.substringAfterLast('/')?.takeIf { it.isNotBlank() },
                canMention = assistTarget(i).searchRoot != null,
                commands = i.model?.commands?.takeIf { armed == null }.orEmpty(),
                local = l.assist,
            ).with(menus).let { assist ->
                if (chat == null || i.workspace == null) assist else assist.copy(connectors = assist.connectors?.restartable(l.restartAsks) { restartCheck(i.workspace, chat) })
            },
        )
    }

    private fun restartCheck(ws: HostWorkspace, chat: ChatSummary): RestartCheck =
        ws.composerConnectors?.check(chat, gateInputs(ws, chat.id)) ?: RestartCheck.Blocked(RestartBlock.NotOpen)

    /** Says in the chat what its agent started without. */
    private fun startedWith(ws: HostWorkspace, configId: String?, launch: LaunchConnectors) {
        connectors?.started(ws, transcriptAgent(ws, configId)?.name ?: "This agent", launch)
    }

    /** Where the top bar's branch comes from. */
    sealed interface BranchSource {
        /** Known from the chat record: a worktree's branch or folder. */
        data class Named(val label: String) : BranchSource

        /** The project folder's checkout, asked of the host. */
        data class Folder(val cwd: String) : BranchSource
    }

    companion object {
        /**
         * The top bar's status (mockup `header()`). A dropped link makes the rest stale, so it
         * comes first; a decision waiting on the user beats a running turn, as on Home's rows. A
         * view-only device cannot answer, so it says that the chat waits, and never Needs you.
         */
        fun headerStatus(phase: ChatPhase, composer: ComposerUiState, drop: ReconnectEscalation.Stage? = null): ChatHeaderStatus? = when {
            drop == ReconnectEscalation.Stage.Offline -> ChatHeaderStatus.Offline
            drop != null -> ChatHeaderStatus.Reconnecting
            phase is ChatPhase.RestoreFailed || phase == ChatPhase.SessionGone -> ChatHeaderStatus.Failed
            composer.asks -> if (composer.viewOnly == null) ChatHeaderStatus.NeedsYou else ChatHeaderStatus.WaitsForAnswer
            composer.busy || composer.sending -> ChatHeaderStatus.Working
            composer.notice is ComposerNotice.TurnError || composer.notice is ComposerNotice.Limit -> ChatHeaderStatus.Failed
            composer.notice is ComposerNotice.Stopped -> ChatHeaderStatus.Stopped
            else -> null
        }

        /**
         * The branch's source for [chat] (`useChatIsolationContext`): a worktree chat names its
         * recorded branch, else its folder; a project-folder chat asks the host. A quick or
         * projectless chat shows no branch.
         */
        fun branchSource(chat: ChatSummary?): BranchSource? {
            if (chat == null || chat.quick || chat.projectId == null) return null
            val worktreeBranch = chat.worktreeBranch?.takeIf { it.isNotBlank() }
            val worktreeFolder = chat.worktreePath?.trimEnd('/', '\\')?.substringAfterLast('/')?.substringAfterLast('\\')?.takeIf { it.isNotBlank() }
            (worktreeBranch ?: worktreeFolder)?.let { return BranchSource.Named(it) }
            return chat.cwd.takeIf { it.isNotBlank() }?.let { BranchSource.Folder(it) }
        }

        /** The folder's branch: its name, "Detached HEAD" on a repo with no branch, null without git or on failure. */
        fun folderBranch(result: WorkspaceResult<GitCommitContext>): String? {
            val context = (result as? WorkspaceResult.Ok)?.value ?: return null
            return context.branch?.takeIf { it.isNotBlank() } ?: DETACHED_HEAD.takeIf { context.hasHead }
        }

        const val DETACHED_HEAD = "Detached HEAD"

        const val VIEW_ONLY = "Messages are off on this phone"
        const val VIEW_ONLY_HOST = "this computer"
        const val SOME_COMPUTER = "your computer"
        const val READ_ONLY = "This agent cannot resume chats, so this chat is read only."
        const val SEND_FAILED = "The message was not sent."
        const val QUESTION_FAILED = "The answer was not sent."
        const val TRY_AGAIN = "Try again."
        const val WORDS_NOT_SENT = "Your words were not sent."
        const val STOP_FAILED = "Couldn't stop the subagent"
        const val TURN_NOT_STOPPED = "The agent was not stopped."
        const val DISCARD_FAILED = "Couldn't discard the changes"
        const val SUBAGENT_GONE = "This subagent is not in the part of the chat loaded on this phone."
        const val PARENT_AGENT = "the parent agent"
        const val ARMED_HINT = "next message"
        const val SWITCH_PREFIX = "Could not switch agent:"
        const val SWITCH_REFUSED = "The agent was not switched."
        const val SWITCH_SAVED_TITLE = "The switch was not saved."
        const val HANDOFF_FAILED = "Could not deliver the handoff prompt:"
        const val MARKER_NOT_SAVED = "Could not save the switch marker. The conversation continues on the new agent, " +
            "but reopening this chat reconnects to the original agent."

        const val MODEL_NOT_CHANGED = "The model was not changed."
        const val MODE_NOT_CHANGED = "The mode was not changed."
        const val SETTING_NOT_CHANGED = "The setting was not changed."
        private val NOT_CHANGED = setOf(MODEL_NOT_CHANGED, MODE_NOT_CHANGED, SETTING_NOT_CHANGED)

        /** Failures without a message that Retry could send. */
        private val NOTHING_TO_SEND_AGAIN =
            setOf(QUESTION_FAILED, ANSWERED_ELSEWHERE, STOP_FAILED, SWITCH_REFUSED, SWITCH_SAVED_TITLE) + NOT_CHANGED

        /** What the composer says when the agent did not take [pick]. */
        fun notChanged(pick: ControlPick): String = when (pick) {
            is ControlPick.Model -> MODEL_NOT_CHANGED
            is ControlPick.Mode -> MODE_NOT_CHANGED
            is ControlPick.Option -> SETTING_NOT_CHANGED
        }

        fun switchRefusal(block: SwitchBlock): String = "$SWITCH_PREFIX ${block.reason}"

        /** Why the message that started a switch did not go out; null when it did, or nothing was started. */
        fun switchFailure(outcome: SwitchOutcome): String? = when (outcome) {
            is SwitchOutcome.Switched -> outcome.handoffError?.let { "$HANDOFF_FAILED $it" }
            is SwitchOutcome.Refused -> switchRefusal(outcome.block)
            is SwitchOutcome.RolledBack -> "$SWITCH_PREFIX ${outcome.message}"
            is SwitchOutcome.Interrupted -> "$SWITCH_PREFIX ${outcome.message}"
            is SwitchOutcome.Cancelled -> null
        }

        const val TICK_MS = 1_000L
        const val ECHO_GRACE_MS = 300L
        const val ECHO_DRAWN_MS = 2_000L
        const val START_READY_MS = 500L
        const val REOPEN_READY_MS = 200L

        /** After an approval the computer asks the new address whether it needs a sign-in, for up to 10 s, before it says how it ended. */
        const val INSTALL_WAIT_MS = 15_000L
        const val STOP_CONFIRM_TIMEOUT_MS = 15_000L

        fun emptyPicker() = ModelPickerState(agentId = "", agentName = "Agent", label = "Agent")
    }
}
