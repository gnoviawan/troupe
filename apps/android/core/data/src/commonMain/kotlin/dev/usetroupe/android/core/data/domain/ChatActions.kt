package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.connectors.ConnectorsRepository
import dev.usetroupe.android.core.data.connectors.LaunchConnectors
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.AnswerQuestionPayload
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.DeleteSessionPayload
import dev.usetroupe.android.core.model.ElicitationAction
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.RenameSessionPayload
import dev.usetroupe.android.core.model.RespondElicitationPayload
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionReopenPayload
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.SpawnOutcome
import dev.usetroupe.android.core.model.TitleSource
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.atomicfu.atomic
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** The result of [ChatActions.newChat]. */
sealed interface NewChatResult {
    data class Started(
        val chatId: SessionId,
        val agentId: AgentId,
        val cwd: String?,
        val prompt: SubmitResult?,
        /** The connectors it runs with, and the ones its agent cannot use. */
        val connectors: LaunchConnectors = LaunchConnectors.None,
        /** What it runs on, as its agent says. */
        val runsOn: SessionControls? = null,
        /** The first thing the reader saw the chat on that its agent did not take: it runs on another one. */
        val refused: RefusedPick? = null,
    ) : NewChatResult

    data class Failed(val code: String?, val message: String?) : NewChatResult
}

/** [message] says why the agent did not take [pick]. Not [byAgent]: the answer never came, so the agent may well take it the next time. */
data class RefusedPick(val pick: ControlPick, val message: String, val byAgent: Boolean = true)

/** The agent of [chatId] did not take a setting that came with its model. The chat goes on with the one it runs on. */
data class RefusedSetting(val chatId: SessionId, val refused: RefusedPick)

/** The result of [ModelAsker.ask]. */
sealed interface AskResult {
    /** [controls] are what the session that was asked runs on, with the settings of that model. */
    data class Offered(val controls: SessionControls) : AskResult

    data class Failed(val code: String?, val message: String?) : AskResult

    /** Another model was asked for before it was this one's turn. */
    data object Overtaken : AskResult
}

/** A session that only answers what a model can be set to ([ChatActions.openToAsk]). */
internal sealed interface AskedSession {
    class Open(val agent: AgentId, val id: SessionId, val controls: SessionControls) : AskedSession

    class Failed(val code: String?, val message: String?) : AskedSession
}

/** The result of [ChatActions.openChat]. */
sealed interface ReopenResult {
    /** A live agent already owns the chat: no spawn, no replay. */
    data class AlreadyLive(val agentId: AgentId) : ReopenResult

    /** Spawned and replayed with `resume_session` or `load_session`; the controls came from the reply. */
    data class Reopened(
        val agentId: AgentId,
        val method: ReopenMethod,
        val connectors: LaunchConnectors = LaunchConnectors.None,
    ) : ReopenResult

    /** The agent cannot replay history: the cached transcript is all there is, and the chat is read-only. */
    data class ReadOnly(val agentId: AgentId) : ReopenResult

    /**
     * [spawned] is the agent that was started for the chat and did not get it. With [reopened] the chat
     * did open, but its agent did not take everything the reader saw it on ([ChatActions.PICK_REFUSED]):
     * nothing may be sent before they know. The next call finds the chat live.
     */
    data class Failed(
        val code: String?,
        val message: String?,
        val spawned: AgentId? = null,
        val reopened: Reopened? = null,
    ) : ReopenResult
}

/** The result of [ChatActions.stop]. */
sealed interface StopResult {
    data object Stopped : StopResult

    /** Nothing is running. */
    data object Idle : StopResult

    data class Failed(val code: String?, val message: String?) : StopResult
}

/** The result of [ChatActions.answerPermission]. */
sealed interface PermissionResult {
    data object Answered : PermissionResult

    /** The host no longer holds the request: another device answered first, or its turn ended. The card is gone. */
    data object AlreadyResolved : PermissionResult

    data class Failed(val code: String?, val message: String?) : PermissionResult
}

/** The result of [ChatActions.answerQuestion]. */
sealed interface QuestionResult {
    /** The host took the answer or the cancel and passed it to the agent. */
    data object Answered : QuestionResult

    /**
     * The host no longer holds the question: another device answered first, its turn ended, or it
     * was withdrawn (`already_resolved`, `stale`, `duplicate`, `web/permissions/questions.rs`).
     */
    data object AlreadyResolved : QuestionResult

    /** Refused or unsent; the question stays so the user can answer again. */
    data class Failed(val code: String?, val message: String?) : QuestionResult
}

/** How the user answers an [ElicitationCard]: only an accept carries content. */
sealed interface ElicitationReply {
    /**
     * Submit. [content] is keyed by [FormField.name], each value the JSON type its
     * [FormField.kind] names, unanswered optional fields left out. A [ElicitationAsk.Url] accept
     * ("Done" after opening the link) sends an empty object, as the web client does
     * (`ElicitationPrompt.tsx` `submit`).
     */
    data class Accept(val content: JsonObject = JsonObject(emptyMap())) : ElicitationReply

    /** The user refused to answer. */
    data object Decline : ElicitationReply

    /** The user dismissed the request without choosing. */
    data object Cancel : ElicitationReply
}

/** The result of [ChatActions.respondElicitation]. */
sealed interface ElicitationResult {
    /**
     * The agent took the answer, or no longer held the request: the host answers both with `{}`
     * (`src-tauri/src/web/ws/agents.rs` `handle_respond_elicitation`). The card is gone.
     */
    data object Answered : ElicitationResult

    /**
     * Refused (`VALIDATION_ERROR`, `ELICITATION_FAILED`) or unsent; the card stays so the user
     * can answer again.
     */
    data class Failed(val code: String?, val message: String?) : ElicitationResult
}

/** The result of [ChatActions.rename]. */
sealed interface RenameResult {
    /** The host stored [title], its own trimmed and bounded form of the one typed. */
    data class Renamed(val title: String) : RenameResult

    /** A blank title, or the one the row already shows: nothing was sent. */
    data object Unchanged : RenameResult

    /** The host refused or never answered; the list shows the title it last stored again. */
    data class Failed(val code: String?, val message: String?) : RenameResult
}

/** The result of [ChatActions.delete]. */
sealed interface DeleteResult {
    /** The chat is gone from the host's history, or already was. */
    data object Deleted : DeleteResult

    data class Failed(val code: String?, val message: String?) : DeleteResult
}

/** The result of [ChatActions.close]. The chat closes on this device whatever the host answers. */
sealed interface CloseResult {
    /** The agent ended the chat's session. */
    data object Closed : CloseResult

    /** No live agent owns the chat, so there was no session to end. */
    data object NotLive : CloseResult

    /** The agent kept its session (`unsupported` when it cannot close one). */
    data class Failed(val code: String?, val message: String?) : CloseResult
}

/** The result, or null when the work ended with its computer. A caller that was cancelled itself stays cancelled. */
internal suspend fun <T : Any> Deferred<T>.awaitOrNull(): T? = try {
    await()
} catch (_: CancellationException) {
    currentCoroutineContext().ensureActive()
    null
}

/**
 * The mutating chat actions: a new chat, sending and queueing a prompt, stopping, answering a
 * permission, reopening a chat that has no live agent, and the drawer row's rename, delete and
 * close.
 *
 * - **New chat** reuses a live agent for the same stored config, else `spawn_agent`, then
 *   `create_session` (protocol.md §3.4). A quick chat omits `cwd` and sends `kind: "quick"`.
 * - **Send, queue, steer and stop** are the [PromptQueue]'s.
 * - **Reopen** spawns the chat's stored config with `sessionId`, then `resume_session` or
 *   `load_session` per the agent's capabilities (`acp-resume-policy.ts:24-30`). An agent that can
 *   do neither leaves the chat read-only over its history. The new agent gets the model, the mode and
 *   the options the chat had, before anything is sent ([startAgentFor]).
 * - **Picks** show at once and go to the agent the chat has. A chat that rests, starts or moves keeps
 *   them for the agent it gets ([pick]).
 * - **Permissions** are answered by ticket, so this device need not be subscribed; an answer the
 *   host takes removes the card by `permission_resolved`, never by our own reply (protocol.md §3.8).
 *   A request the host no longer holds leaves through [onPermissionSettled]: it may have sent no event.
 * - **Questions** are answered by ticket too, but the host sends no event for an answer, so the
 *   question leaves the transcript through [onQuestionSettled] once the host takes it or no longer
 *   holds it. **Elicitations** follow the same path through [onElicitationSettled].
 * - **Rename, delete and close** follow `lib/chat-rename.ts`, `deleteHistorySession` and
 *   `closeSession` (`stores/acp-store/slices/session.ts`). A rename shows at once in [chats] and
 *   goes back on a refusal; a delete leaves [chats] when the host confirms; a close ends the
 *   agent's session, and the chat stays in history to reopen later.
 */
class ChatActions(
    private val link: HostLink,
    private val agents: AgentsRepository,
    private val picker: PickerRepository,
    private val scope: CoroutineScope,
    clock: () -> Long = ::epochMillis,
    private val idFactory: () -> String = ::randomUuid,
    turnEnds: Flow<TurnEnded>? = null,
    /** The host's busy flag for a chat (`chat_activity.busy`); a busy chat queues instead of sending. */
    private val hostBusy: (SessionId) -> Boolean = { false },
    /** Whether the host recorded a steer as part of the chat ([PromptQueue]). */
    steerLanded: suspend (chatId: SessionId, steerId: String) -> Recorded? = { _, _ -> Recorded(emptySet()) },
    /** The chat list a rename or delete shows at once; null leaves the list to the host's watch. */
    private val chats: ChatsRepository? = null,
    /** Takes a permission request the host no longer holds off the transcript that shows it ([TranscriptRepository.settlePermission]). */
    private val onPermissionSettled: (requestId: String) -> Unit = {},
    /** Takes an answered question off the transcript that shows it ([TranscriptRepository.settleQuestion]). */
    private val onQuestionSettled: (questionId: String) -> Unit = {},
    /** Takes an answered elicitation off the transcript that shows it ([TranscriptRepository.settleElicitation]). */
    private val onElicitationSettled: (requestId: String) -> Unit = {},
    /** What a chat starts with; null starts every chat without connectors. */
    private val connectors: ConnectorsRepository? = null,
    /** Keeps what an agent's new session started with, by config id ([AgentCatalogs.keep]). */
    private val onAgentControls: suspend (configId: String, controls: SessionControls) -> Unit = { _, _ -> },
) {
    private val queue = PromptQueue(link, agents, scope, clock, idFactory, turnEnds, hostBusy, steerLanded, picker::hasPending, ::pickRefusal)

    private val settler = PickSettler(picker, agents)

    /** By chat: the last time its agent did not take a pick. Who waited for that agent has to hear it too. */
    private val refusals = ConcurrentMap<SessionId, Refusal>()

    private class Refusal(val problems: List<PickProblem>, reopened: ReopenResult.Reopened?) {
        val result = ReopenResult.Failed(PICK_REFUSED, problems.joinToString(" ") { it.text }, reopened = reopened)
    }

    /** By chat: the last of [refusedSettings]. */
    private val lastSetting = ConcurrentMap<SessionId, RefusedSetting>()

    private val _refusedSettings = MutableSharedFlow<RefusedSetting>(extraBufferCapacity = 16)

    /** What a chat has to say although nothing was held back for it. */
    val refusedSettings: SharedFlow<RefusedSetting> = _refusedSettings.asSharedFlow()

    /** The newest rename per chat and the title the host last stored before it, for a rollback. */
    private val renames = ConcurrentMap<String, PendingRename>()
    private val renameSeq = atomic(0L)

    /** By chat: held by the one that decides which agent the chat runs on ([decideAgent]). */
    private val agentRights = ConcurrentMap<SessionId, Mutex>()

    /** The agents a chat of this phone is made on now, once per chat ([joining]). */
    private val joined = MutableStateFlow<List<AgentId>>(emptyList())

    /** The agents on their way, by config: the question for an agent's models and a chat share one. */
    private val spawns = ConcurrentMap<String, Deferred<Attempt<ReadyAgent>>>()

    /** An agent that can take a chat. */
    private class ReadyAgent(val id: AgentId, val capabilities: AgentCapabilities)

    private data class PendingRename(val seq: Long, val confirmed: String, val confirmedSource: TitleSource?)

    /** One chat's prompt state; the flow is stable per chat. */
    fun prompt(chatId: SessionId): StateFlow<PromptState> = queue.state(chatId)

    /** Whether a turn runs in [chatId], of this phone or of anyone else. */
    internal fun busy(chatId: SessionId): Boolean = prompt(chatId).value.busy(hostBusy(chatId))

    /** [PromptQueue.submit]. */
    fun submit(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks? = null, turnId: TurnId? = null): SubmitResult =
        queue.submit(chatId, agentId, text, blocks, turnId)

    /** [PromptQueue.steer]. */
    fun steer(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks? = null, id: TurnId? = null): SubmitResult? =
        queue.steer(chatId, agentId, text, blocks, id)

    /** [PromptQueue.steerQueued]. */
    fun steerQueued(chatId: SessionId, queuedId: String) = queue.steerQueued(chatId, queuedId)

    /** [PromptQueue.idle]. */
    internal fun idle(chatId: SessionId) = queue.idle(chatId)

    /** [PromptQueue.hold]. */
    internal fun hold(chatId: SessionId) = queue.hold(chatId)

    /** [PromptQueue.sendFirst]. */
    internal fun sendFirst(chatId: SessionId, agentId: AgentId, text: String, turnId: TurnId): Deferred<WsResult<SendPromptReply>> =
        queue.sendFirst(chatId, agentId, text, turnId)

    /** [PromptQueue.release]. */
    internal fun release(chatId: SessionId) = queue.release(chatId)

    /** [PromptQueue.pause]. */
    internal fun pause(chatId: SessionId) = queue.pause(chatId)

    /** Removes a queued prompt the user took back. */
    fun cancelQueued(chatId: SessionId, queuedId: String) = queue.cancel(chatId, queuedId)

    /** [PromptQueue.move]. */
    fun moveQueued(chatId: SessionId, queuedId: String, toIndex: Int) = queue.move(chatId, queuedId, toIndex)

    /** [PromptQueue.stop]. */
    suspend fun stop(chatId: SessionId): StopResult = queue.stop(chatId)

    /**
     * Answers a permission card. [optionId] null denies (`RequestPermissionOutcome::Cancelled`);
     * otherwise it must be one of the card's options. The command id makes the answer idempotent
     * across a reconnect (protocol.md §3.8, §4.4).
     */
    suspend fun answerPermission(
        requestId: String,
        agentId: AgentId?,
        optionId: String?,
    ): PermissionResult {
        val reply = link.command(
            WsMethods.RespondPermission,
            RespondPermissionPayload(agentId = agentId, requestId = requestId, optionId = optionId),
            CommandId(idFactory()),
        )
        if (reply.okOrNull() != null) return PermissionResult.Answered
        val error = reply.errOrNull() ?: return PermissionResult.Failed(null, reply.failureText())
        if (error.code.value !in UNANSWERABLE) return PermissionResult.Failed(error.code.value, error.message)
        onPermissionSettled(requestId)
        return PermissionResult.AlreadyResolved
    }

    /**
     * Answers an agent question with the picked option [values], plus at most one typed answer
     * where the question allows it. Null or empty [values] cancels, as the web composer's dismiss
     * does (`AskUserQuestion.tsx`); the host refuses an empty list. Ledgered like a permission
     * answer, so a resend after a reconnect replays the first outcome (`web/command_ledger/class.rs`).
     */
    suspend fun answerQuestion(questionId: String, agentId: AgentId?, values: List<String>?): QuestionResult {
        val reply = link.command(
            WsMethods.AnswerQuestion,
            AnswerQuestionPayload(agentId = agentId, questionId = questionId, values = values?.takeIf { it.isNotEmpty() }),
            CommandId(idFactory()),
        )
        val error = reply.errOrNull()
        val result = when {
            reply.okOrNull() != null -> QuestionResult.Answered
            error == null -> QuestionResult.Failed(null, reply.failureText())
            error.code.value in UNANSWERABLE -> QuestionResult.AlreadyResolved
            else -> QuestionResult.Failed(error.code.value, error.message)
        }
        if (result !is QuestionResult.Failed) onQuestionSettled(questionId)
        return result
    }

    /**
     * Answers an MCP elicitation of [agentId] with `respond_elicitation`. Ledgered like a question
     * answer, so a resend after a reconnect replays the first outcome (`web/command_ledger/class.rs`).
     */
    suspend fun respondElicitation(requestId: String, agentId: AgentId, reply: ElicitationReply): ElicitationResult {
        val (action, content) = when (reply) {
            is ElicitationReply.Accept -> ElicitationAction.Accept to reply.content
            ElicitationReply.Decline -> ElicitationAction.Decline to null
            ElicitationReply.Cancel -> ElicitationAction.Cancel to null
        }
        val response = link.command(
            WsMethods.RespondElicitation,
            RespondElicitationPayload(agentId = agentId, requestId = requestId, action = action, content = content),
            CommandId(idFactory()),
        )
        if (response.okOrNull() == null) {
            val error = response.errOrNull()
            return if (error != null) {
                ElicitationResult.Failed(error.code.value, error.message)
            } else {
                ElicitationResult.Failed(null, response.failureText())
            }
        }
        onElicitationSettled(requestId)
        return ElicitationResult.Answered
    }

    /**
     * `rename_session`: stores [title] as the chat's own title (`local_alias`), for project and
     * quick chats alike (`src-tauri/src/web/ws/sessions.rs` `handle_rename_session`). The trimmed
     * title shows at once. A blank title, or the one the row shows, sends nothing. When the host
     * refuses, the title it last stored comes back, but only for the newest rename of the chat:
     * an older failure never undoes a newer title (`renameChat`, `lib/chat-rename.ts`).
     */
    suspend fun rename(chatId: SessionId, title: String): RenameResult {
        val next = title.trim()
        val row = chats?.chats?.value?.firstOrNull { it.id == chatId }
        if (next.isEmpty() || next == row?.displayTitle) return RenameResult.Unchanged
        val seq = renameSeq.incrementAndGet()
        val earlier = renames[chatId.value]
        renames[chatId.value] = PendingRename(
            seq = seq,
            confirmed = earlier?.confirmed ?: row?.title.orEmpty(),
            confirmedSource = earlier?.confirmedSource ?: row?.titleSource,
        )
        chats?.showTitle(chatId, next, TitleSource.LocalAlias)
        val reply = link.request(WsMethods.RenameSession, RenameSessionPayload(chatId, next))
        val stored = reply.okOrNull()
        if (stored != null) {
            val canonical = stored.title?.takeIf { it.isNotEmpty() } ?: next
            val pending = renames[chatId.value]
            if (pending?.seq == seq) {
                renames.remove(chatId.value)
                chats?.showTitle(chatId, canonical, TitleSource.LocalAlias)
            } else if (pending != null) {
                // A newer rename is in flight; this stored title is the one its refusal restores.
                renames[chatId.value] = pending.copy(confirmed = canonical, confirmedSource = TitleSource.LocalAlias)
            }
            return RenameResult.Renamed(canonical)
        }
        DataLog.warn("rename_session failed: ${reply.failureLabel()}")
        val pending = renames[chatId.value]
        if (pending?.seq == seq) {
            renames.remove(chatId.value)
            chats?.showTitle(chatId, pending.confirmed, pending.confirmedSource)
        }
        return RenameResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
    }

    /**
     * `delete_session`: removes the chat from the host's history (`sessions.rs`
     * `handle_delete_session`). An already-absent chat answers `deleted: false`, which is the same
     * end state. The row leaves [chats] once the host confirms, never before, so a refused delete
     * cannot hide a chat that still exists (`deleteHistorySession`). It takes the chat's right, as
     * [close] does.
     */
    suspend fun delete(chatId: SessionId): DeleteResult =
        holdingRight(chatId) { deleteHeld(chatId) }.awaitOrNull() ?: DeleteResult.Failed(null, NO_ANSWER)

    private suspend fun deleteHeld(chatId: SessionId): DeleteResult {
        val reply = link.command(WsMethods.DeleteSession, DeleteSessionPayload(chatId), CommandId(idFactory()))
        if (reply.okOrNull() == null) {
            DataLog.warn("delete_session failed: ${reply.failureLabel()}")
            return DeleteResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
        }
        renames.remove(chatId.value)
        refusals.remove(chatId)
        lastSetting.remove(chatId)
        queue.forget(chatId)
        chats?.forget(chatId)
        return DeleteResult.Deleted
    }

    /**
     * `close_session` on the agent that owns the chat (`lifecycle.rs` `handle_close_session`).
     * The host forgets the chat's launch recipe whatever the agent answers, and an agent without
     * `session/close` answers `unsupported`; either way the chat closes here, as `closeSession`
     * does, and its queued prompts go. Then `list_agents` is read again, so a later tap reopens
     * the chat instead of reusing a session the agent has ended.
     *
     * It takes the chat's right ([decideAgent]). An agent that is starting for the chat, or a move to
     * another account, ends first and is what closes; without that it would go on for a closed chat.
     */
    suspend fun close(chatId: SessionId): CloseResult {
        queue.clear(chatId)
        return holdingRight(chatId) { closeHeld(chatId) }.awaitOrNull() ?: CloseResult.Failed(null, NO_ANSWER)
    }

    private suspend fun closeHeld(chatId: SessionId): CloseResult {
        val agentId = agents.agentFor(chatId)?.id ?: return CloseResult.NotLive
        val reply = link.command(WsMethods.CloseSession, AgentSessionPayload(agentId, chatId), CommandId(idFactory()))
        if (reply.okOrNull() == null) {
            DataLog.warn("close_session failed: ${reply.failureLabel()}")
            return CloseResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
        }
        agents.refresh()
        return CloseResult.Closed
    }

    /**
     * Starts a chat on [entry]'s agent and, when [draft] is not blank or [blocks] carry content, sends it.
     *
     * A project chat runs in [cwd], a worktree of the project, or in the project's own
     * [Project.path]; the host tells a worktree chat by its folder (`web/ws/projects.rs`). A quick
     * chat ([project] null) omits `cwd` and lets the host pick a folder. A pre-picked [modelId], its
     * [settings] by option id and [modeId] are applied after `create_session`, because all three are
     * per session, and before the prompt. The settings come after the model, which decides which there
     * are; one that it does not have is left out, so the model keeps its own value. The mode comes
     * last, so that nothing after it can change what the chat may do unasked. A mode that is only the shown default ([modePicked] false)
     * comes from what this phone knew last, so it is set only when the agent starts in one that
     * [goesPast] it. When the agent refuses the mode nothing is sent and the chat goes again: it
     * could otherwise do more, or less, than the user allowed.
     * [turnId] is the caller's id for the first prompt, as in [submit]; [onCreated] runs once the
     * chat is there and before that prompt is on its way.
     */
    suspend fun newChat(
        project: Project?,
        entry: ComposerAgentEntry,
        draft: String? = null,
        modelId: String? = null,
        blocks: PromptBlocks? = null,
        modeId: String? = null,
        settings: List<Pair<String, JsonPrimitive>> = emptyList(),
        turnId: TurnId? = null,
        cwd: String? = null,
        modePicked: Boolean = true,
        onCreated: suspend (SessionId) -> Unit = {},
    ): NewChatResult {
        if (project != null && project.path == null) {
            return NewChatResult.Failed("project_has_no_path", "${project.name} has no folder on the computer.")
        }
        val spawned = agentOf(entry, project?.id)
        val agent = spawned.valueOrNull() ?: return NewChatResult.Failed(spawned.failureCode(), spawned.failureMessage())
        val agentId = agent.id
        val (launch, createReply) = joining(agentId) {
            val launch = connectors?.forLaunch(agent.capabilities) ?: LaunchConnectors.None
            val reply = attempt(
                WsMethods.CreateSession,
                CreateSessionPayload(
                    agentId = agentId,
                    cwd = project?.let { cwd ?: it.path },
                    mcpServers = launch.servers,
                    ephemeral = false,
                    projectId = project?.id,
                    kind = if (project == null) KIND_QUICK else null,
                ),
                commandId = CommandId(idFactory()),
            )
            reply.valueOrNull()?.let { arrived(it.sessionId, agentId) }
            launch to reply
        }
        val created = createReply.valueOrNull()
            ?: return NewChatResult.Failed(createReply.failureCode(), createReply.failureMessage())
        connectors?.gave(created.sessionId, agentId, launch)
        val offered = SessionControls(models = created.models, modes = created.modes, configOptions = created.configOptions.orEmpty())
        started(entry.configId, offered)
        picker.seed(created.sessionId, agentId, created.models, created.modes, created.configOptions)
        suspend fun settle(): PickProblem? = settler.settle(created.sessionId, agentId, entry.name, entry.templateId).firstOrNull()
        // These come from what the phone knew, and only the mode has to be right.
        val shown: List<ControlPick> = listOfNotNull(modelId?.let(ControlPick::Model)) + settings.map { (id, value) -> ControlPick.Option(id, value) }
        shown.forEach { picker.show(created.sessionId, it) }
        val notTaken = settle() ?: picker.reported(created.sessionId).let { now -> shown.firstOrNull { !now.offers(it) } }?.let { notOffered(entry.name, it, own = false) }
        val real = picker.reported(created.sessionId).currentModeId
        val mode = modeId?.takeIf { modePicked || (!real.isNullOrEmpty() && goesPast(entry.templateId, real, shown = it)) }?.let(ControlPick::Mode)
        if (mode != null) if (modePicked) picker.pick(created.sessionId, mode) else picker.show(created.sessionId, mode)
        val refusal = if (mode == null) null else settle()
        if (refusal != null) {
            val left = if (delete(created.sessionId) is DeleteResult.Failed) " An empty chat stayed on the computer." else ""
            return NewChatResult.Failed("mode_refused", refusal.nothingSent + left)
        }
        val hasPrompt = !draft.isNullOrBlank() || blocks?.wire?.isNotEmpty() == true
        if (hasPrompt) onCreated(created.sessionId)
        val prompt = if (hasPrompt) submit(created.sessionId, agentId, draft.orEmpty(), blocks, turnId) else null
        return NewChatResult.Started(created.sessionId, agentId, created.cwd, prompt, launch, picker.reported(created.sessionId), notTaken?.let { RefusedPick(it.pick, it.text, byAgent = !it.unanswered) })
    }

    /**
     * Opens a session to ask [entry]'s agent what a new chat could run with, as the desktop does for an
     * agent it has no catalog of (`slices/launch.ts` `prepareChat`). The host keeps it out of history, and
     * [dropAsked] has to end it. The agent keeps running, so the chat that follows starts sooner.
     */
    internal suspend fun openToAsk(project: Project, entry: ComposerAgentEntry): AskedSession {
        val agent = agentOf(entry, project.id)
        val agentId = agent.valueOrNull()?.id ?: return AskedSession.Failed(agent.failureCode(), agent.failureMessage())
        val reply = joining(agentId) {
            attempt(
                WsMethods.CreateSession,
                CreateSessionPayload(agentId = agentId, cwd = project.path, ephemeral = true, projectId = project.id),
                commandId = CommandId(idFactory()),
            )
        }
        val session = reply.valueOrNull() ?: return AskedSession.Failed(reply.failureCode(), reply.failureMessage())
        val controls = SessionControls(models = session.models, modes = session.modes, configOptions = session.configOptions.orEmpty())
        return AskedSession.Open(agentId, session.sessionId, controls.onItsModelOption())
    }

    /** On the host's own scope: it goes also when the launcher is left before this is done, or once the connection is back. */
    internal fun dropAsked(session: AskedSession.Open) {
        scope.launch { attempt(WsMethods.DisposeEphemeralSession, AgentSessionPayload(session.agent, session.id), CommandId(idFactory())) }
    }

    /** A session of the agent [configId] just started with [controls], before any pick. */
    internal fun started(configId: String, controls: SessionControls) {
        scope.launch { onAgentControls(configId, controls) }
    }

    /** Runs [create], which makes a chat on [agent]: the agent list does not show that one yet, so [isJoined] does. */
    internal suspend fun <T> joining(agent: AgentId, create: suspend () -> T): T {
        joined.update { it + agent }
        try {
            return create()
        } finally {
            joined.update { it - agent }
        }
    }

    /**
     * [chat] was made on [agent]. The host told of the agent before the chat was on it, and does not tell
     * when the chat arrives, so the list is read again; [isJoined] holds until it was. The first prompt
     * knows its agent and does not wait for the list; every later caller does.
     */
    internal suspend fun arrived(chat: SessionId, agent: AgentId) {
        agents.opened(chat, agent)
        joined.update { it + agent }
        holdingRight(chat) { agents.refresh() }.invokeOnCompletion { joined.update { it - agent } }
    }

    /** Whether a chat of this phone is on its way to [agent]. Ending the agent would end that one too. */
    internal fun isJoined(agent: AgentId): Boolean = agent in joined.value

    /** The live agent of [entry]'s stored config, else a new one; callers at the same time get the same one. */
    private suspend fun agentOf(entry: ComposerAgentEntry, projectId: ProjectId?): Attempt<ReadyAgent> {
        val config = entry.config
            ?: return Attempt.Failed("agent_not_ready", "${entry.name} is not ready to start a chat.")
        if (!config.spawnable) return Attempt.Failed("invalid_agent_config", "${entry.name} has no launch command.")
        agents.agentForConfig(config.key)?.let { return Attempt.Ok(ReadyAgent(it.id, it.capabilities)) }
        // Started outside the map: an eager start can end, and leave the map, before it is in it.
        val spawned = spawns.computeIfAbsent(config.key) {
            scope.async(start = CoroutineStart.LAZY) {
                val reply = spawn(config, projectId, sessionId = null)
                reply.valueOrNull()?.let { Attempt.Ok(ReadyAgent(it.agentId, it.capabilities)) } ?: Attempt.Failed(reply.failureCode(), reply.failureMessage())
            }
        }
        if (spawned.start()) {
            scope.launch {
                // Until the agent is in the list, a caller finds it here.
                if (spawned.await().valueOrNull() != null) agents.refresh()
                spawns.remove(config.key)
            }
        }
        return try {
            spawned.await()
        } catch (e: CancellationException) {
            // The spawn ended with its computer; a caller that still waits gets its message back.
            currentCoroutineContext().ensureActive()
            Attempt.Failed(null, NO_ANSWER)
        }
    }

    /**
     * Makes [chat] writable again when no live agent owns it: spawn its stored config with
     * `sessionId`, then replay per the agent's capabilities. [entry] is the picker row for the
     * chat's `config:` namespace; when null it is looked up, and a missing config is a failure
     * (the chat stays readable from history). A caller that had to wait looks for the agent itself:
     * it finds the one the other caller started, or tries again when that did not work.
     *
     * The answer comes when the agent has everything the reader sees the chat on, also the picks of a
     * moment ago. When it did not take one, the answer is a failure with the reason.
     */
    suspend fun openChat(chat: ChatSummary, entry: ComposerAgentEntry? = null): ReopenResult {
        val known = refusals[chat.id]
        return decideAgent(chat, entry) { start ->
            // The list may only not show yet which agent this phone or another device put the chat on.
            live(chat.id, known) ?: if (agents.refresh() == null) noAnswer else live(chat.id, known) ?: start()
        } ?: noAnswer
    }

    /**
     * The agent that has [chat], with the picks it did not have yet. Null when there is none. A refusal
     * since [known] is one the caller has to hear, as the chat no longer runs on what they saw. The
     * caller holds the chat's right.
     */
    private suspend fun live(chat: SessionId, known: Refusal?): ReopenResult? {
        refusals[chat]?.takeIf { it !== known }?.let { return it.result }
        val agent = agents.agentFor(chat) ?: return null
        val problems = holding(chat, settler.settle(chat, agent.id, agent.name, agent.configId, keepIfGone = true))
        if (problems.isNotEmpty()) return refused(chat, problems, reopened = null)
        return agents.agentFor(chat)?.let { ReopenResult.AlreadyLive(it.id) }
    }

    /** Has the agent of [chat] take the picks it does not have yet. Why it did not, or null. The caller holds the chat's right. */
    internal suspend fun settlePicks(chat: SessionId): String? =
        if (picker.hasPending(chat)) (live(chat, refusals[chat]) as? ReopenResult.Failed)?.message else null

    /** [problems] when one of them holds a message back. Else none, and the chat says them ([refusedSettings]). */
    private fun holding(chat: SessionId, problems: List<PickProblem>): List<PickProblem> {
        if (problems.isEmpty() || problems.any { it.holds }) return problems
        val refused = RefusedPick(problems.first().pick, problems.joinToString(" ") { it.text }, byAgent = problems.none { it.unanswered })
        _refusedSettings.tryEmit(RefusedSetting(chat, refused).also { lastSetting[chat] = it })
        return emptyList()
    }

    private fun refused(chat: SessionId, problems: List<PickProblem>, reopened: ReopenResult.Reopened?): ReopenResult.Failed =
        Refusal(problems, reopened).also { refusals[chat] = it }.result

    /**
     * The reader picked a model, a mode or an option for [chat]. It shows at once. The agent the chat has
     * gets it now, or once it is certain which one that is; a chat without one keeps it for the next.
     * A failure says why the agent did not take it, and then the chat shows again what it runs on. When
     * the pick went along with a start, who asked for the start hears that. A model comes with the
     * [settings] it was last used with; one that it does not have any more is left out.
     */
    suspend fun pick(chat: SessionId, pick: ControlPick, settings: List<ControlPick.Option> = emptyList()): ControlResult {
        // Before the wait: whoever has the right now sets this one along with their own.
        val known = refusals[chat]
        val knownSetting = lastSetting[chat]
        fun refusal() = refusals[chat]?.takeIf { it !== known }?.problems?.firstOrNull { it.pick === pick }
        picker.pick(chat, pick)
        settings.forEach { picker.pickAlong(chat, it) }
        return scope.async {
            holdingRight(chat) {
                val refused = refusal() ?: run {
                    live(chat, known = refusals[chat])
                    refusal()
                }
                val setting = lastSetting[chat]?.takeIf { it !== knownSetting }?.refused
                when {
                    refused != null -> ControlResult.Failed(PICK_REFUSED, refused.text)
                    setting?.byAgent == false -> ControlResult.SettingUnanswered
                    else -> ControlResult.Ok
                }
            }.await()
        }.awaitOrNull() ?: ControlResult.Failed(null, NO_ANSWER)
    }

    /** The agent a message for [chat] can go to right now. Null also while a pick is on its way to it: then [openChat] waits for that. */
    fun readyAgent(chat: SessionId): AgentId? = agents.agentFor(chat)?.id?.takeUnless { picker.hasPending(chat) }

    /** Waits until the agent of [chat] has every pick. Why the next message may not go to it, when it may not. */
    private suspend fun pickRefusal(chat: SessionId): String? {
        val known = refusals[chat]
        val now = holdingRight(chat) { live(chat, known) ?: ReopenResult.Failed(null, NO_AGENT) }.awaitOrNull()
        return (now as? ReopenResult.Failed)?.message
    }

    private val noAnswer = ReopenResult.Failed(null, NO_ANSWER)

    /**
     * Runs [decide] with the right to say which agent [chat] runs on. One caller per chat has the right,
     * the others wait in line, so nobody starts an agent between what [decide] reads and what it does.
     * Its `start` is the only way to start an agent for a chat that exists. [decide] must not ask for the
     * right again, so it cannot use [openChat].
     *
     * It runs in [scope], and the right goes back when it ends: a caller that leaves does not cut it
     * off. One that leaves while it waits never gets the right. Null when the computer went away.
     */
    internal suspend fun <T : Any> decideAgent(
        chat: ChatSummary,
        entry: ComposerAgentEntry? = null,
        decide: suspend (start: suspend () -> ReopenResult) -> T,
    ): T? {
        val seen = picker.controlsFor(chat.id).value.currentModeId
        return holdingRight(chat.id) { decide { startAgentFor(chat, entry, seen) } }.awaitOrNull()
    }

    /** Waits for the right to say which agent [chat] runs on, then starts [work] with it, as [decideAgent] says. */
    private suspend fun <T> holdingRight(chat: SessionId, work: suspend () -> T): Deferred<T> {
        val right = agentRights.computeIfAbsent(chat) { Mutex() }
        right.lock()
        val running = scope.async { work() }
        // Not in the coroutine: one that never ran, because the computer is gone, has to give it back too.
        running.invokeOnCompletion { right.unlock() }
        return running
    }

    /**
     * A new agent starts on its own model and in its own mode. So it gets what the chat had before, and
     * the reader's picks since then, while the right to the chat is still held: whatever is sent to the
     * chat, by a typed message, a restart or a move to another account, comes after that. A mode that
     * never asks was confirmed when it was picked, so putting it back asks nothing. But when the chat
     * was put in a mode that asks less than [seen], the one shown here when this was asked for, the
     * chat opens in it and the answer is a failure that says so: nothing goes out in a mode nobody saw.
     */
    private suspend fun startAgentFor(chat: ChatSummary, entry: ComposerAgentEntry?, seen: String?): ReopenResult {
        val stored = entry ?: picker.entryForConfig(chat.agentConfigId)
        val config = stored?.config ?: return ReopenResult.Failed("agent_missing", "This chat's agent is no longer configured.")
        val spawnReply = spawn(config, chat.projectId, sessionId = chat.id)
        val spawned = spawnReply.valueOrNull()
            ?: return ReopenResult.Failed(spawnReply.failureCode(), spawnReply.failureMessage())
        val method = reopenMethod(spawned.capabilities)
        if (method == ReopenMethod.Local) return ReopenResult.ReadOnly(spawned.agentId)
        val launch = connectors?.forLaunch(spawned.capabilities)
        val payload = SessionReopenPayload(
            agentId = spawned.agentId,
            sessionId = chat.id,
            cwd = chat.cwd,
            // Left out when the list could not be read: the host then connects the ones the chat had.
            mcpServers = launch?.takeUnless { it.listUnread }?.servers,
        )
        // Before the agent has the chat: from then on the computer knows only what that one starts on.
        picker.reopening(chat.id, link.pageTail(chat.id, limit = 1), seen, stored.templateId)
        try {
            val opened = reopen(spawned.agentId, method, payload, launch ?: LaunchConnectors.None, stored)
            if (opened !is ReopenResult.Failed || opened.reopened != null || !picker.hasUnseenMode(chat.id)) return opened
            // The chat shows the other mode from now on, so the next try would not know that it is news.
            return opened.copy(message = listOfNotNull(opened.message, "$MODE_CHANGED.").joinToString(" "))
        } finally {
            picker.reopenEnded(chat.id)
        }
    }

    private suspend fun reopen(
        agentId: AgentId,
        method: ReopenMethod,
        payload: SessionReopenPayload,
        launch: LaunchConnectors,
        entry: ComposerAgentEntry,
    ): ReopenResult {
        val reply = when (method) {
            ReopenMethod.Resume -> attempt(WsMethods.ResumeSession, payload, CommandId(idFactory()))
            ReopenMethod.Load -> attempt(WsMethods.LoadSession, payload, CommandId(idFactory()))
            ReopenMethod.Local -> return ReopenResult.ReadOnly(agentId)
        }
        val outcome = reply.valueOrNull()
            ?: return ReopenResult.Failed(reply.failureCode(), reply.failureMessage(), spawned = agentId)
        agents.opened(payload.sessionId, agentId)
        if (payload.mcpServers != null) connectors?.gave(payload.sessionId, agentId, launch)
        picker.reopened(payload.sessionId, agentId, outcome)
        // Read before the right to this chat goes back, so the next caller finds the agent.
        agents.refresh()
        // Last, so that nobody can pick something between this and what the caller sends.
        val problems = holding(payload.sessionId, settler.settle(payload.sessionId, agentId, entry.name, entry.templateId))
        val reopened = ReopenResult.Reopened(agentId, method, launch)
        return if (problems.isEmpty()) reopened else refused(payload.sessionId, problems, reopened)
    }

    private suspend fun spawn(config: StoredAgentConfig, projectId: ProjectId?, sessionId: SessionId?): Attempt<SpawnOutcome> =
        attempt(
            WsMethods.SpawnAgent,
            SpawnAgentPayload(config = config.toAgentConfig(), projectId = projectId, sessionId = sessionId),
            commandId = CommandId(idFactory()),
        )

    private sealed interface Attempt<out T> {
        data class Ok<T>(val value: T) : Attempt<T>

        data class Failed(val code: String?, val message: String?) : Attempt<Nothing>
    }

    /** The value of an [Attempt.Ok], else null (`Attempt.Ok` is generic, so this is the one cast). */
    @Suppress("UNCHECKED_CAST")
    private fun <T> Attempt<T>.valueOrNull(): T? = (this as? Attempt.Ok<T>)?.value

    private fun Attempt<*>.failureCode(): String? = (this as? Attempt.Failed)?.code

    private fun Attempt<*>.failureMessage(): String? = (this as? Attempt.Failed)?.message

    /** A journaled call, typed as [Attempt] so every caller can surface the same reason. */
    private suspend fun <P, R> attempt(
        method: WsMethod<P, R>,
        payload: P,
        commandId: CommandId,
    ): Attempt<R> {
        val reply = link.command(method, payload, commandId)
        val value = reply.okOrNull()
        if (value != null) return Attempt.Ok(value)
        DataLog.warn("${method.type.value} failed: ${reply.failureLabel()}")
        val error = reply.errOrNull()
        return if (error != null) {
            Attempt.Failed(error.code.value, error.message)
        } else {
            Attempt.Failed(null, reply.failureText())
        }
    }

    companion object {
        /** `create_session.kind` for a chat with no project. */
        const val KIND_QUICK: String = "quick"

        internal const val NO_ANSWER = "The computer did not answer."

        /** The code of a failure that is only a pick the agent did not take. */
        const val PICK_REFUSED: String = "pick_refused"

        private const val NO_AGENT = "No agent on the computer has this chat."

        /** Refusals that mean the host no longer holds the request (`RespondError` and `QuestionRespondError` `wire_code`). */
        private val UNANSWERABLE: Set<String> = setOf("already_resolved", "stale", "duplicate")
    }
}
