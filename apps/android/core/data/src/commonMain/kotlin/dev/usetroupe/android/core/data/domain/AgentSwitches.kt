package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.connectors.ConnectorsRepository
import dev.usetroupe.android.core.data.connectors.LaunchConnectors
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.KillAgentPayload
import dev.usetroupe.android.core.model.RecordAgentSwitchPayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** The agent a chat switches to: its stored config and the name the picker shows. */
data class SwitchTarget(val configId: String, val name: String)

/** The step a running switch is on, in order. */
enum class SwitchStep {
    /** Reusing the live agent for the target config, else `spawn_agent`. */
    Spawning,

    /** `create_session` in the chat's folder and project. */
    Session,

    /** The picker seeded from the `create_session` reply. */
    Configured,

    /** `record_agent_switch` on the old chat. */
    Recorded,

    /** The handoff prompt to the new chat. */
    Sent,
}

/**
 * One chat's switch (`AGENT-SWITCH-DESIGN.md` §5.1). It lives in memory, as the PWA's `switching`
 * does (`stores/acp-store/slices/switch.ts`): a process death forgets an armed switch, and a
 * half-done one is recovered from the host (the owed handoff, [AgentSwitches.submit]).
 */
sealed interface SwitchState {
    data object Idle : SwitchState

    /** Picked; the next send runs it. */
    data class Armed(val target: SwitchTarget) : SwitchState

    data class Running(val target: SwitchTarget, val attempt: SwitchAttempt, val step: SwitchStep) : SwitchState

    /**
     * [step] got no answer from the host, so it may or may not have happened. The next send retries
     * with [attempt]'s ids and the host's command ledger replays whatever did happen; a cancel
     * kills the agent the attempt spawned.
     */
    data class Failed(val target: SwitchTarget, val attempt: SwitchAttempt, val step: SwitchStep, val message: String) : SwitchState

    /** The agent the composer is pointed at while this state holds, if not the chat's own. */
    val armedTarget: SwitchTarget?
        get() = when (this) {
            Idle -> null
            is Armed -> target
            is Running -> target
            is Failed -> target
        }
}

/**
 * One execution's ids, minted once. A retry of a [SwitchState.Failed] attempt resends every step
 * with the same ids, so the host's command ledger answers a step it already ran with its first
 * result (`src-tauri/src/web/command_ledger/class.rs`: `spawn_agent` and `create_session` are
 * `create()` with `Replay::Entity`, `record_agent_switch` is `command(Replay::Payload)`,
 * `send_prompt` keys on its turn id, `kill_agent` is `idempotent()`).
 *
 * [agentId] is the agent the attempt reused or spawned, once known; [spawned] is set before
 * `spawn_agent` goes out, so a retry resends that spawn instead of adopting a live agent, and a
 * rollback knows the agent is this switch's own.
 */
data class SwitchAttempt(
    val spawnCommand: CommandId,
    val createCommand: CommandId,
    val recordCommand: CommandId,
    val killCommand: CommandId,
    val handoffTurn: TurnId,
    val agentId: AgentId? = null,
    val spawned: Boolean = false,
    /** Chosen once: the host refuses a resent `create_session` whose payload changed. */
    val connectors: LaunchConnectors? = null,
)

/** Why a switch cannot run now, with the PWA's sentence (`switchBlockedReason`, `stores/acp-store/helpers.ts`). */
sealed interface SwitchBlock {
    val reason: String

    /** It clears without the user, so a switch can be picked meanwhile and stays picked. */
    val passes: Boolean get() = false

    data object TurnRunning : SwitchBlock {
        override val reason = "the agent is still working on a turn — cancel it or wait for it to finish before switching"
        override val passes = true
    }

    data object Moving : SwitchBlock {
        override val reason = "this chat is moving to another account. Send again once it is there"
        override val passes = true
    }

    data object Restarting : SwitchBlock {
        override val reason = "this chat is restarting. Send again once it is back"
        override val passes = true
    }

    data object Restoring : SwitchBlock {
        override val reason = "the chat history is still being restored — wait for it to finish before switching"
    }

    data object Queued : SwitchBlock {
        override val reason = "queued prompts are waiting — let them send before switching"
    }

    data object Permission : SwitchBlock {
        override val reason = "a permission request is waiting for your answer before switching"
    }

    data object Question : SwitchBlock {
        override val reason = "the agent asked a question — answer it before switching"
    }

    data object BackgroundSubagents : SwitchBlock {
        override val reason = "background subagents are still running — switching would stop them"
    }

    data object BackgroundCommands : SwitchBlock {
        override val reason = "commands are still running in the background — switching would stop them"
    }

    data object SameAgent : SwitchBlock {
        override val reason = "that agent already owns this chat"
    }

    data class UnknownAgent(val configId: String) : SwitchBlock {
        override val reason get() = "unknown agent config $configId"
    }

    /** The config has no launch command, or is not installed on the computer. */
    data class NotReady(val name: String) : SwitchBlock {
        override val reason get() = "$name is not ready to start a chat"
    }

    /** The chat left the host's index. */
    data object ChatGone : SwitchBlock {
        override val reason = "this chat is not on the computer any more"
    }
}

/** What the chat is doing at the moment of arming or sending: the inputs of `switchBlockedReason`. */
data class SwitchGateInputs(
    /** A turn is live or open, or the agent works outside one. */
    val turnRunning: Boolean = false,
    /** The transcript is the cache or still loading: a summary built now would be partial. */
    val restoring: Boolean = false,
    val queued: Boolean = false,
    val permission: Boolean = false,
    val question: Boolean = false,
    val backgroundSubagents: Boolean = false,
    val backgroundCommands: Boolean = false,
    /** The chat goes to another account, restarts for new connectors, or goes to another agent. Each waits for the others. */
    val moving: Boolean = false,
    val restarting: Boolean = false,
    val switching: Boolean = false,
)

/**
 * The one gate the sheet and the send both read, so they never disagree. Busy reasons come first,
 * in the PWA's order, then the target checks (`armAgentSwitch` / `switchAgent`, `slices/switch.ts`).
 * [entry] is the picker row for [target], null when no config has that id.
 */
fun switchGate(inputs: SwitchGateInputs, fromConfigId: String?, target: SwitchTarget, entry: ComposerAgentEntry?): SwitchBlock? = when {
    inputs.moving -> SwitchBlock.Moving
    inputs.restarting -> SwitchBlock.Restarting
    inputs.turnRunning -> SwitchBlock.TurnRunning
    inputs.restoring -> SwitchBlock.Restoring
    inputs.queued -> SwitchBlock.Queued
    inputs.permission -> SwitchBlock.Permission
    inputs.question -> SwitchBlock.Question
    inputs.backgroundSubagents -> SwitchBlock.BackgroundSubagents
    inputs.backgroundCommands -> SwitchBlock.BackgroundCommands
    target.configId == fromConfigId -> SwitchBlock.SameAgent
    entry == null -> SwitchBlock.UnknownAgent(target.configId)
    !entry.ready -> SwitchBlock.NotReady(entry.name)
    else -> null
}

/** What a switch came to, one per send or cancel. [chatId] is the chat switched away from. */
sealed interface SwitchOutcome {
    val chatId: SessionId

    /**
     * The switch is durable: [to] continues the chat. [markerSaved] false means the host never got
     * the marker, so reopening the old chat later reconnects to its agent. [handoffError] is a
     * handoff the new chat refused before it went out; that chat then owes it.
     */
    data class Switched(
        override val chatId: SessionId,
        val to: SessionId,
        val markerSaved: Boolean,
        val handoffError: String?,
        /** The connectors the new agent got, and the ones it cannot use. */
        val connectors: LaunchConnectors = LaunchConnectors.None,
    ) : SwitchOutcome

    /** The gate was shut at send time: nothing went out. A block that [passes][SwitchBlock.passes] keeps the switch armed. */
    data class Refused(override val chatId: SessionId, val block: SwitchBlock) : SwitchOutcome

    /** The host refused [step]: the old chat stays as it was, and an agent spawned for the switch is gone. */
    data class RolledBack(override val chatId: SessionId, val step: SwitchStep, val message: String) : SwitchOutcome

    /** [step] got no answer: the switch waits in [SwitchState.Failed] for a retry or a cancel. */
    data class Interrupted(override val chatId: SessionId, val step: SwitchStep, val message: String) : SwitchOutcome

    /** One-shot, not a state: after a cancel nothing is left to draw, and the chat is [SwitchState.Idle] again. */
    data class Cancelled(override val chatId: SessionId) : SwitchOutcome
}

/** The handoff the new agent reads (`handoff-summary.ts` `HandoffSummaryResult`). */
data class HandoffPrompt(
    /** The marker's summary, `# Conversation handoff` first; empty when there was nothing to summarize. */
    val summaryText: String,
    /** `send_prompt.content`: the summary, then `---`, then the draft. */
    val wire: List<ContentBlock>,
    /** `displayContent`: the draft alone, what the transcript shows as the user's message. */
    val display: List<ContentBlock>,
)

/**
 * Builds handoffs. The builder reads tool-call projections that live in `feature/chat`, which this
 * module must not depend on, so the app injects it (design §5.2).
 */
interface HandoffBuilder {
    /** The handoff from [transcript], the chat switched away from, carrying [draft]. */
    fun build(transcript: TranscriptModel, fromAgentName: String?, draft: OutgoingPrompt): HandoffPrompt

    /** [draft] behind a summary built earlier (the owed handoff). */
    fun prefix(summaryText: String, draft: OutgoingPrompt): HandoffPrompt

    /** No summary at all: only the draft goes out. For a host with no builder wired (tests, the bench build). */
    object DraftOnly : HandoffBuilder {
        override fun build(transcript: TranscriptModel, fromAgentName: String?, draft: OutgoingPrompt): HandoffPrompt = prefix("", draft)

        override fun prefix(summaryText: String, draft: OutgoingPrompt): HandoffPrompt {
            val wire = draft.blocks?.wire ?: listOf(ContentBlock.Text(draft.text))
            return HandoffPrompt(summaryText, wire, draft.blocks?.display ?: wire)
        }
    }
}

/**
 * Switches a running chat to another agent from this phone, the way the PWA does
 * (`slices/switch.ts` `armAgentSwitch` and `switchAgent`): picking arms, the next send runs
 * `spawn_agent` (or reuses the live agent for the config), `create_session` in the chat's folder,
 * `record_agent_switch` on the old chat, then the handoff `send_prompt` on the new one.
 *
 * Half-done switches. The PWA keeps `switching` in memory, drops a second send with
 * `inFlightAgentSwitches` (`switch.ts:60`, `:236-237`), and on a spawn or create failure rolls back:
 * the old chat stays live and a just-spawned agent with no session is killed (`switch.ts:688-703`).
 * Here [SwitchState] is the same in-memory state, and `Armed → Running` is one compare-and-set, so
 * a second send is ignored. A host refusal rolls back the same way. No answer at all leaves the
 * attempt in [SwitchState.Failed] to retry with the same command ids. After the marker the switch
 * is durable: a lost handoff is sent with the new chat's next message ([submit]).
 *
 * The switch runs in [scope], the host's domain scope, so leaving the chat does not cancel it.
 */
class AgentSwitches(
    private val link: HostLink,
    private val agents: AgentsRepository,
    private val picker: PickerRepository,
    private val actions: ChatActions,
    private val chats: ChatsRepository,
    private val transcripts: TranscriptRepository,
    private val scope: CoroutineScope,
    private val handoff: HandoffBuilder,
    private val idFactory: () -> String = ::randomUuid,
    /** What the new agent starts with; null starts it without connectors. */
    private val connectors: ConnectorsRepository? = null,
) {
    private val states = ConcurrentMap<String, MutableStateFlow<SwitchState>>()

    /** Summaries of the switches this process ran, by the new chat's id. */
    private val summaries = ConcurrentMap<String, String>()

    /** The turn that carried each chat's handoff, once one went out from this process. */
    private val dispatched = ConcurrentMap<String, TurnId>()

    private val _outcomes = MutableSharedFlow<SwitchOutcome>(extraBufferCapacity = 16)
    val outcomes: SharedFlow<SwitchOutcome> = _outcomes.asSharedFlow()

    /** One chat's switch; the flow is stable per chat. */
    fun state(chatId: SessionId): StateFlow<SwitchState> = flow(chatId).asStateFlow()

    /**
     * Points the chat's next send at [target]. A block that clears on its own, like a running turn, does
     * not stop that: [send] checks it again. Any other block is returned, and an earlier pick is
     * dropped, as `setSwitchRejection` clears `switching`.
     */
    fun arm(chatId: SessionId, target: SwitchTarget, gate: SwitchGateInputs): SwitchBlock? {
        val flow = flow(chatId)
        val current = flow.value
        if (current is SwitchState.Running) return null
        val block = gateFor(chatId, target, gate)?.takeUnless { it.passes }
        if (current is SwitchState.Failed) abandon(current.attempt)
        flow.value = if (block == null) SwitchState.Armed(target) else SwitchState.Idle
        return block
    }

    /** Back to the chat's own agent. A failed attempt's spawned agent is killed. */
    fun cancel(chatId: SessionId) {
        val flow = flow(chatId)
        val current = flow.value
        if (current !is SwitchState.Armed && current !is SwitchState.Failed) return
        if (!flow.compareAndSet(current, SwitchState.Idle)) return
        if (current is SwitchState.Failed) abandon(current.attempt)
        _outcomes.tryEmit(SwitchOutcome.Cancelled(chatId))
    }

    /**
     * Runs the armed (or failed) switch with [draft] as the new agent's first message. Does nothing
     * when nothing is armed or a switch already runs. Every result arrives on [outcomes]. [turnId] is
     * the handoff's turn; a retry takes the new one, since a failed attempt never got to its handoff.
     */
    fun send(chatId: SessionId, draft: OutgoingPrompt, gate: SwitchGateInputs, turnId: TurnId = TurnId(idFactory())) {
        val flow = flow(chatId)
        val current = flow.value
        val target = current.armedTarget ?: return
        if (current is SwitchState.Running) return
        val block = gateFor(chatId, target, gate)
        if (block != null) {
            if (!block.passes) {
                if (current is SwitchState.Failed) abandon(current.attempt)
                flow.compareAndSet(current, SwitchState.Idle)
            }
            _outcomes.tryEmit(SwitchOutcome.Refused(chatId, block))
            return
        }
        val chat = chatOf(chatId) ?: return
        val attempt = (current as? SwitchState.Failed)?.attempt?.copy(handoffTurn = turnId) ?: newAttempt(turnId)
        val running = SwitchState.Running(target, attempt, SwitchStep.Spawning)
        if (!flow.compareAndSet(current, running)) return
        scope.launch { execute(chat, target, attempt, draft, flow) }
    }

    /**
     * Sends on [chatId] through [ChatActions.submit], first putting an owed handoff in front of the
     * draft (design §5.4). A chat owes one when it continues another, holds no message of its own,
     * and no handoff from this process is in flight or landed. The summary is the one this process
     * built, else the old chat's marker. Converges: once it goes out, the next send is plain.
     */
    fun submit(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks?, turnId: TurnId? = null): SubmitResult {
        val summary = owedSummary(chatId) ?: return actions.submit(chatId, agentId, text, blocks, turnId)
        val prompt = if (summary.isEmpty()) {
            DataLog.warn("owed handoff for ${chatId.value} has no summary; sending the draft alone")
            null
        } else {
            handoff.prefix(summary, OutgoingPrompt(text, blocks))
        }
        val result = actions.submit(chatId, agentId, text, prompt?.let { PromptBlocks(it.wire, it.display.ifEmpty { null }) } ?: blocks, turnId)
        markDispatched(chatId, result)
        return result
    }

    private suspend fun execute(chat: ChatSummary, target: SwitchTarget, start: SwitchAttempt, draft: OutgoingPrompt, flow: MutableStateFlow<SwitchState>) {
        var attempt = start
        fun step(step: SwitchStep) {
            flow.value = SwitchState.Running(target, attempt, step)
        }
        val config = picker.entryForConfig(target.configId)?.config
            ?: return rollBack(chat.id, attempt, SwitchStep.Spawning, SwitchBlock.UnknownAgent(target.configId).reason, flow)
        val summary = handoff.build(
            // The user can have left the chat while the message waited for the chats it names.
            transcripts.lastSeen(chat.id) ?: TranscriptModel(chat.id),
            chat.agentConfigId?.let(picker::entryForConfig)?.name,
            draft,
        )

        // Set once an agent was picked here; a retry has its connectors already.
        var capabilities: AgentCapabilities? = null
        if (attempt.agentId == null) {
            val live = if (attempt.spawned) null else agents.agentForConfig(target.configId)
            if (live != null) {
                attempt = attempt.copy(agentId = live.id)
                capabilities = live.capabilities
            } else {
                attempt = attempt.copy(spawned = true)
                step(SwitchStep.Spawning)
                val reply = link.command(
                    WsMethods.SpawnAgent,
                    SpawnAgentPayload(config = config.toAgentConfig(), projectId = chat.projectId, sessionId = null),
                    attempt.spawnCommand,
                )
                val spawned = reply.okOrNull() ?: return fail(chat.id, target, attempt, SwitchStep.Spawning, reply, flow)
                attempt = attempt.copy(agentId = spawned.agentId)
                capabilities = spawned.capabilities
            }
        }
        val agentId = checkNotNull(attempt.agentId)
        val createReply = actions.joining(agentId) {
            capabilities?.let { attempt = attempt.copy(connectors = connectors?.forLaunch(it)) }
            step(SwitchStep.Session)
            val reply = link.command(
                WsMethods.CreateSession,
                CreateSessionPayload(
                    agentId = agentId,
                    // A quick chat names its folder too, or the host mints a new one (`projects.rs` quick-folder reuse).
                    cwd = chat.cwd.ifBlank { null },
                    mcpServers = attempt.connectors?.servers.orEmpty(),
                    ephemeral = false,
                    projectId = chat.projectId,
                    kind = if (chat.quick) ChatActions.KIND_QUICK else null,
                ),
                attempt.createCommand,
            )
            reply.okOrNull()?.let { actions.arrived(it.sessionId, agentId) }
            reply
        }
        val launch = attempt.connectors ?: LaunchConnectors.None
        val created = createReply.okOrNull() ?: return fail(chat.id, target, attempt, SwitchStep.Session, createReply, flow)
        val next = created.sessionId
        connectors?.gave(next, agentId, launch)

        step(SwitchStep.Configured)
        picker.seed(next, agentId, created.models, created.modes, created.configOptions)
        actions.started(target.configId, SessionControls(models = created.models, modes = created.modes, configOptions = created.configOptions.orEmpty()))

        step(SwitchStep.Recorded)
        val record = link.command(
            WsMethods.RecordAgentSwitch,
            RecordAgentSwitchPayload(
                sessionId = chat.id,
                fromConfigId = chat.agentConfigId.orEmpty(),
                toConfigId = target.configId,
                newSessionId = next,
                summaryText = summary.summaryText,
            ),
            attempt.recordCommand,
        )
        val markerSaved = record.okOrNull() != null
        if (!markerSaved) DataLog.warn("record_agent_switch failed: ${record.failureLabel()}")
        summaries[next.value] = summary.summaryText

        step(SwitchStep.Sent)
        val result = actions.submit(
            next,
            agentId,
            text = "",
            blocks = PromptBlocks(summary.wire, summary.display.ifEmpty { null }),
            turnId = attempt.handoffTurn,
        )
        markDispatched(next, result)
        flow.value = SwitchState.Idle
        val handoffError = (result as? SubmitResult.Rejected)?.let { it.message ?: it.code ?: "The handoff was not sent." }
        _outcomes.emit(SwitchOutcome.Switched(chat.id, next, markerSaved, handoffError, launch))
    }

    /** A refusal rolls back; no answer at all waits for a retry with the same ids. */
    private suspend fun fail(chatId: SessionId, target: SwitchTarget, attempt: SwitchAttempt, step: SwitchStep, reply: WsResult<*>, flow: MutableStateFlow<SwitchState>) {
        val message = reply.failureText() ?: "The computer did not answer."
        if (reply.errOrNull() != null) return rollBack(chatId, attempt, step, message, flow)
        flow.value = SwitchState.Failed(target, attempt, step, message)
        _outcomes.emit(SwitchOutcome.Interrupted(chatId, step, message))
    }

    private suspend fun rollBack(chatId: SessionId, attempt: SwitchAttempt, step: SwitchStep, message: String, flow: MutableStateFlow<SwitchState>) {
        killOrphan(attempt)
        flow.value = SwitchState.Idle
        _outcomes.emit(SwitchOutcome.RolledBack(chatId, step, message))
    }

    private fun abandon(attempt: SwitchAttempt) {
        if (attempt.spawned && attempt.agentId != null) scope.launch { killOrphan(attempt) }
    }

    /** `kill_agent` for the agent this attempt spawned, unless it owns a chat by now (`killSpawnedAgentIfUnused`). */
    private suspend fun killOrphan(attempt: SwitchAttempt) {
        val agentId = attempt.agentId ?: return
        if (!attempt.spawned) return
        if (agents.agents.value.any { it.id == agentId && it.ownsSession.isNotEmpty() }) return
        val reply = link.command(WsMethods.KillAgent, KillAgentPayload(agentId), attempt.killCommand)
        if (reply.okOrNull() == null) DataLog.warn("kill_agent failed: ${reply.failureLabel()}")
    }

    /** The summary [chatId] still owes its agent ("" when unknown), or null when it owes none. */
    private fun owedSummary(chatId: SessionId): String? {
        val remembered = summaries[chatId.value]
        if (remembered == null && chatOf(chatId)?.continuedFrom == null) return null
        val model = transcripts.observe(chatId)?.value ?: return null
        if (model.items.any { it is TranscriptItem.UserMessage && !it.spliced }) return null
        if (dispatched[chatId.value] != null && !handoffFailed(chatId)) return null
        return remembered ?: model.switches.firstOrNull { it.newSessionId == chatId }?.summaryText.orEmpty()
    }

    /** The handoff turn ended in an error with nothing waiting to resend it. */
    private fun handoffFailed(chatId: SessionId): Boolean {
        val prompt = actions.prompt(chatId).value
        return !prompt.running && prompt.queued.isEmpty() && prompt.lastError != null
    }

    private fun markDispatched(chatId: SessionId, result: SubmitResult) {
        when (result) {
            is SubmitResult.Sent -> dispatched[chatId.value] = result.turnId
            is SubmitResult.Queued -> dispatched[chatId.value] = TurnId(result.id)
            is SubmitResult.Steering, is SubmitResult.Rejected -> Unit
        }
    }

    private fun gateFor(chatId: SessionId, target: SwitchTarget, gate: SwitchGateInputs): SwitchBlock? {
        val chat = chatOf(chatId) ?: return SwitchBlock.ChatGone
        return switchGate(gate, chat.agentConfigId, target, picker.entryForConfig(target.configId))
    }

    private fun chatOf(chatId: SessionId): ChatSummary? = chats.chats.value.firstOrNull { it.id == chatId }

    private fun newAttempt(handoffTurn: TurnId) = SwitchAttempt(
        spawnCommand = CommandId(idFactory()),
        createCommand = CommandId(idFactory()),
        recordCommand = CommandId(idFactory()),
        killCommand = CommandId(idFactory()),
        handoffTurn = handoffTurn,
    )

    private fun flow(chatId: SessionId): MutableStateFlow<SwitchState> =
        states.computeIfAbsent(chatId.value) { MutableStateFlow(SwitchState.Idle) }
}
