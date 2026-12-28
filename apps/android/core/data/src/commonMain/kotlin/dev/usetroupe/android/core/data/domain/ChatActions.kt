package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.composer.attachmentSummary
import dev.usetroupe.android.core.data.composer.promptPreviewText
import dev.usetroupe.android.core.data.composer.promptText
import dev.usetroupe.android.core.data.composer.sentAttachments
import dev.usetroupe.android.core.data.connectors.ConnectorsRepository
import dev.usetroupe.android.core.data.connectors.LaunchConnectors
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.AnswerQuestionPayload
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.DeleteSessionPayload
import dev.usetroupe.android.core.model.ElicitationAction
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.RenameSessionPayload
import dev.usetroupe.android.core.model.RespondElicitationPayload
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionReopenPayload
import dev.usetroupe.android.core.model.SpawnAgentPayload
import dev.usetroupe.android.core.model.SpawnOutcome
import dev.usetroupe.android.core.model.TitleSource
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.RequestFailure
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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * A prompt's ACP blocks (`components/chat/composer-send-blocks.ts` `ComposerSend` `blocks`): [wire]
 * goes out as `send_prompt.content`, and [display], when set, as `displayContent`, the copy the
 * host records as the user's message (`src-tauri/src/web/ws/prompts.rs:84-88`).
 */
data class PromptBlocks(val wire: List<ContentBlock>, val display: List<ContentBlock>? = null)

/**
 * A prompt waiting for the running turn to finish. The queue is client-side only (protocol.md §3.7).
 * [text] is what the user typed; [blocks] is set when the prompt carries attachments, mentions or
 * skills, and then it is what goes out.
 */
data class QueuedPrompt(val id: String, val text: String, val createdAt: Long, val blocks: PromptBlocks? = null) {
    /** The queue's Edit puts the text back into the draft, so it is offered only when no attachment would be lost. */
    val textOnly: Boolean get() = shown.let { it.isNotEmpty() && it.all { block -> block is ContentBlock.Text } }

    /** The whole prompt as its bubble will show it, pill tokens included (`PromptQueuePanel.tsx:74`). */
    val displayText: String get() = shown.promptText()

    /** The bubble the timeline shows above the composer: one readable line, at most [PREVIEW_CHARS], or what it carries. */
    val preview: String
        get() {
            val readable = promptPreviewText(displayText).ifEmpty { attachmentSummary(sentAttachments(shown)) }
            val line = readable.lineSequence().first().take(PREVIEW_CHARS)
            return if (readable.length > PREVIEW_CHARS) "$line…" else line
        }

    /** The blocks its bubble will show. */
    val shown: List<ContentBlock> get() = blocks?.let { it.display ?: it.wire } ?: listOf(ContentBlock.Text(text))

    companion object {
        const val PREVIEW_CHARS: Int = 80
    }
}

/** Whether a chat's prompts can go out. */
sealed interface PromptRoute {
    /** They go to the agent that has the chat; [agentId] took the last one. */
    data class Open(val agentId: AgentId? = null) : PromptRoute

    /** The chat is on its way to another agent: every prompt waits in the queue. */
    data object Held : PromptRoute

    /** That way ended half done. The queue waits for it to go on, or for the next prompt the user sends. */
    data object Paused : PromptRoute
}

/** One chat's prompt turn and its queue. */
data class PromptState(
    val running: Boolean = false,
    val turnId: TurnId? = null,
    val route: PromptRoute = PromptRoute.Open(),
    val queued: List<QueuedPrompt> = emptyList(),
    val lastError: PromptError? = null,
) {
    /** The agent that took the last prompt. */
    val agentId: AgentId? get() = (route as? PromptRoute.Open)?.agentId

    /** The state's own "running" or the host's busy flag, for a Stop button that is always honest. */
    fun busy(hostBusy: Boolean): Boolean = running || hostBusy
}

/** A refused prompt: the wire code (`rate_limited`, `agent_auth_required`, ...) and its message. */
data class PromptError(val code: String?, val message: String)

/** The result of [ChatActions.submit]. */
sealed interface SubmitResult {
    /** Minted a turn id and sent it; the reply arrives when the turn ends. */
    data class Sent(val turnId: TurnId) : SubmitResult

    /** The chat is busy, so the prompt waits for the current turn to end. */
    data class Queued(val id: String, val position: Int) : SubmitResult

    data class Rejected(val code: String?, val message: String?) : SubmitResult
}

/** The result of [ChatActions.newChat]. */
sealed interface NewChatResult {
    data class Started(
        val chatId: SessionId,
        val agentId: AgentId,
        val cwd: String?,
        val prompt: SubmitResult?,
        /** The connectors it runs with, and the ones its agent cannot use. */
        val connectors: LaunchConnectors = LaunchConnectors.None,
    ) : NewChatResult

    data class Failed(val code: String?, val message: String?) : NewChatResult
}

/** The result of [ChatActions.askControls]. */
sealed interface AskResult {
    /** What a new session of the agent starts with. */
    data class Offered(val controls: SessionControls) : AskResult

    data class Failed(val code: String?, val message: String?) : AskResult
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

    /** [spawned] is the agent that was started for the chat and did not get it. */
    data class Failed(val code: String?, val message: String?, val spawned: AgentId? = null) : ReopenResult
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
 * - **Send** mints `turnId` and sends it as `command_id` too; the socket journals it and resends
 *   the same turn after a reconnect (protocol.md §4.4). While a turn runs, the prompt waits in
 *   [PromptState.queued]; a `rate_limited` refusal puts it back at the head of the queue.
 * - **Reopen** spawns the chat's stored config with `sessionId`, then `resume_session` or
 *   `load_session` per the agent's capabilities (`acp-resume-policy.ts:24-30`). An agent that can
 *   do neither leaves the chat read-only over its history.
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
    private val clock: () -> Long = ::epochMillis,
    private val idFactory: () -> String = ::randomUuid,
    turnEnds: Flow<TurnEnded>? = null,
    /** The host's busy flag for a chat (`chat_activity.busy`); a busy chat queues instead of sending. */
    private val hostBusy: (SessionId) -> Boolean = { false },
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
    private val prompts = ConcurrentMap<String, MutableStateFlow<PromptState>>()

    /** The newest rename per chat and the title the host last stored before it, for a rollback. */
    private val renames = ConcurrentMap<String, PendingRename>()
    private val renameSeq = atomic(0L)

    /** The agents on their way, by config: the question for an agent's models and a chat share one. */
    private val spawns = ConcurrentMap<String, Deferred<Attempt<ReadyAgent>>>()

    /** An agent that can take a chat. */
    private class ReadyAgent(val id: AgentId, val capabilities: AgentCapabilities)

    /** By chat: held by the one that decides which agent the chat runs on ([decideAgent]). */
    private val agentRights = ConcurrentMap<SessionId, Mutex>()

    private data class PendingRename(val seq: Long, val confirmed: String, val confirmedSource: TitleSource?)

    init {
        if (turnEnds != null) {
            scope.launch {
                turnEnds.collect { ended -> onTurnEnded(ended) }
            }
        }
    }

    /** One chat's prompt state; the flow is stable per chat. */
    fun prompt(chatId: SessionId): StateFlow<PromptState> =
        prompts.computeIfAbsent(chatId.value) { MutableStateFlow(PromptState()) }.asStateFlow()

    /**
     * Sends [text], or [blocks] when the prompt carries more than text, or queues it when the chat
     * is busy. A prompt with neither is rejected before any frame goes out. The send itself runs in
     * [scope]: `send_prompt` answers only when the turn ends, so blocking the caller until then
     * would freeze the composer. A caller-minted [turnId] is sent as is: the host's echo then carries
     * it, so a screen that already shows the message knows it again. A queued prompt gets a fresh one
     * when it goes out.
     */
    fun submit(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks? = null, turnId: TurnId? = null): SubmitResult {
        val body = text.trim()
        val wire = blocks?.takeIf { it.wire.isNotEmpty() }
        if (body.isEmpty() && wire == null) return SubmitResult.Rejected("empty_prompt", "Type a message first.")
        val flow = promptFlow(chatId)
        val current = flow.value
        if (current.running || current.route == PromptRoute.Held || hostBusy(chatId)) {
            val queued = QueuedPrompt(idFactory(), body, clock(), wire)
            flow.value = current.copy(queued = current.queued + queued)
            return SubmitResult.Queued(queued.id, current.queued.size)
        }
        val turn = turnId ?: TurnId(idFactory())
        flow.value = current.copy(running = true, turnId = turn, route = PromptRoute.Open(agentId), lastError = null)
        scope.launch { dispatch(chatId, flow, agentId, body, wire, turn) }
        return SubmitResult.Sent(turn)
    }

    /** Keeps [chatId]'s prompts in the queue while the chat goes to another agent, until [sendFirst], [release] or [pause]. */
    internal fun hold(chatId: SessionId) {
        promptFlow(chatId).update { it.copy(route = PromptRoute.Held) }
    }

    /**
     * The first prompt on the agent [chatId] came to: ahead of the queue, which follows when its turn
     * ends. Answers what the host said. A refused one is not queued, the caller sends it again.
     */
    internal fun sendFirst(chatId: SessionId, agentId: AgentId, text: String, turnId: TurnId): Deferred<WsResult<SendPromptReply>> {
        val flow = promptFlow(chatId)
        flow.update { it.copy(running = true, turnId = turnId, route = PromptRoute.Open(agentId), lastError = null) }
        return scope.async {
            link.sendPrompt(SendPromptPayload(agentId, chatId, text = text, turnId = turnId)).also { settle(chatId, flow, turnId, it) }
        }
    }

    /** The chat stays with the agent it has: a held queue goes on. */
    internal fun release(chatId: SessionId) {
        val flow = promptFlow(chatId)
        if (flow.value.route != PromptRoute.Held) return
        flow.update { it.copy(route = PromptRoute.Open()) }
        if (!hostBusy(chatId)) flush(chatId, flow)
    }

    /** The chat got stuck between two agents: a held queue waits. */
    internal fun pause(chatId: SessionId) {
        promptFlow(chatId).update { if (it.route == PromptRoute.Held) it.copy(route = PromptRoute.Paused) else it }
    }

    /** Removes a queued prompt the user took back. */
    fun cancelQueued(chatId: SessionId, queuedId: String) {
        val flow = prompts[chatId.value] ?: return
        flow.value = flow.value.copy(queued = flow.value.queued.filterNot { it.id == queuedId })
    }

    /**
     * Moves a queued prompt to [toIndex] (`moveQueued`, `PromptQueuePanel.tsx` drag). The queue sends
     * top to bottom, so the head goes next. An unknown id leaves the queue as it is.
     */
    fun moveQueued(chatId: SessionId, queuedId: String, toIndex: Int) {
        val flow = prompts[chatId.value] ?: return
        val queue = flow.value.queued.toMutableList()
        val from = queue.indexOfFirst { it.id == queuedId }
        if (from < 0) return
        val item = queue.removeAt(from)
        queue.add(toIndex.coerceIn(0, queue.size), item)
        flow.value = flow.value.copy(queued = queue)
    }

    /** `cancel_prompt`: the turn then ends with `prompt_complete` `cancelled`. Queued prompts stay. */
    suspend fun stop(chatId: SessionId): StopResult {
        val flow = promptFlow(chatId)
        val current = flow.value
        val agentId = current.agentId ?: agents.agentFor(chatId)?.id
        if (!current.running && agents.agentFor(chatId) == null) return StopResult.Idle
        if (agentId == null) return StopResult.Failed(null, "No live agent owns this chat.")
        val reply = link.request(WsMethods.CancelPrompt, AgentSessionPayload(agentId, chatId))
        if (reply.okOrNull() != null) return StopResult.Stopped
        return StopResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
    }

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
     * cannot hide a chat that still exists (`deleteHistorySession`).
     */
    suspend fun delete(chatId: SessionId): DeleteResult {
        val reply = link.command(WsMethods.DeleteSession, DeleteSessionPayload(chatId), CommandId(idFactory()))
        if (reply.okOrNull() == null) {
            DataLog.warn("delete_session failed: ${reply.failureLabel()}")
            return DeleteResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
        }
        renames.remove(chatId.value)
        prompts.remove(chatId.value)
        chats?.forget(chatId)
        return DeleteResult.Deleted
    }

    /**
     * `close_session` on the agent that owns the chat (`lifecycle.rs` `handle_close_session`).
     * The host forgets the chat's launch recipe whatever the agent answers, and an agent without
     * `session/close` answers `unsupported`; either way the chat closes here, as `closeSession`
     * does, and its queued prompts go. Then `list_agents` is read again, so a later tap reopens
     * the chat instead of reusing a session the agent has ended.
     */
    suspend fun close(chatId: SessionId): CloseResult {
        prompts[chatId.value]?.value = PromptState()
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
     * chat ([project] null) omits `cwd` and lets the host pick a folder. A pre-picked [modelId],
     * [modeId] or [configOption] is applied after `create_session`, because all three are per
     * session, and before the prompt. A mode that is only the shown default ([modePicked] false)
     * comes from what this phone knew last, so it is set only when the agent starts in one that
     * [goesPast] it. When the agent refuses the mode nothing is sent and the chat goes again: it
     * could otherwise do more, or less, than the user allowed.
     * [turnId] is the caller's id for the first prompt, as in [submit].
     */
    suspend fun newChat(
        project: Project?,
        entry: ComposerAgentEntry,
        draft: String? = null,
        modelId: String? = null,
        blocks: PromptBlocks? = null,
        modeId: String? = null,
        configOption: Pair<String, JsonPrimitive>? = null,
        turnId: TurnId? = null,
        cwd: String? = null,
        modePicked: Boolean = true,
    ): NewChatResult {
        if (project != null && project.path == null) {
            return NewChatResult.Failed("project_has_no_path", "${project.name} has no folder on the host.")
        }
        val spawned = agentOf(entry, project?.id)
        val agent = spawned.valueOrNull() ?: return NewChatResult.Failed(spawned.failureCode(), spawned.failureMessage())
        val agentId = agent.id
        val launch = connectors?.forLaunch(agent.capabilities) ?: LaunchConnectors.None
        val createReply = attempt(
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
        val created = createReply.valueOrNull()
            ?: return NewChatResult.Failed(createReply.failureCode(), createReply.failureMessage())
        agents.opened(created.sessionId, agentId)
        // The host told of the agent before the chat was on it, and does not tell when the chat arrives.
        // The first prompt knows its agent and does not wait for the list; every later caller does.
        holdingRight(created.sessionId) { agents.refresh() }
        val offered = SessionControls(models = created.models, modes = created.modes, configOptions = created.configOptions.orEmpty())
        scope.launch { onAgentControls(entry.configId, offered) }
        picker.seed(created.sessionId, agentId, created.models, created.modes, created.configOptions)
        val refusal = applyPicks(created.sessionId, agentId, modelId, configOption) { real ->
            modeId?.takeIf { modePicked || (!real.isNullOrEmpty() && goesPast(entry.configId, real, shown = it)) }
        }
        if (refusal != null) {
            val left = if (delete(created.sessionId) is DeleteResult.Failed) " An empty chat stayed on the computer." else ""
            val mode = if (modePicked) "the mode you picked" else "the mode shown"
            return NewChatResult.Failed("mode_refused", "${entry.name} did not switch to $mode, so nothing was sent. $refusal".trim() + left)
        }
        val hasPrompt = !draft.isNullOrBlank() || blocks?.wire?.isNotEmpty() == true
        val prompt = if (hasPrompt) submit(created.sessionId, agentId, draft.orEmpty(), blocks, turnId) else null
        return NewChatResult.Started(created.sessionId, agentId, created.cwd, prompt, launch)
    }

    /**
     * Asks [entry]'s agent what a new chat could run with, as the desktop does for an agent it has
     * no catalog of (`slices/launch.ts` `prepareChat`): a session the host keeps out of history,
     * dropped once it has answered. The agent keeps running, so the chat that follows starts sooner.
     */
    suspend fun askControls(project: Project, entry: ComposerAgentEntry): AskResult {
        val agent = agentOf(entry, project.id)
        val agentId = agent.valueOrNull()?.id ?: return AskResult.Failed(agent.failureCode(), agent.failureMessage())
        val reply = attempt(
            WsMethods.CreateSession,
            CreateSessionPayload(agentId = agentId, cwd = project.path, ephemeral = true, projectId = project.id),
            commandId = CommandId(idFactory()),
        )
        val session = reply.valueOrNull() ?: return AskResult.Failed(reply.failureCode(), reply.failureMessage())
        val controls = SessionControls(models = session.models, modes = session.modes, configOptions = session.configOptions.orEmpty())
        // On the host's own scope: the session goes also when the launcher is left before this is done.
        scope.launch { attempt(WsMethods.DisposeEphemeralSession, AgentSessionPayload(agentId, session.sessionId), CommandId(idFactory())) }
        onAgentControls(entry.configId, controls)
        return AskResult.Offered(controls)
    }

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
            Attempt.Failed(null, "The computer did not answer.")
        }
    }

    /**
     * Makes [chat] writable again when no live agent owns it: spawn its stored config with
     * `sessionId`, then replay per the agent's capabilities. [entry] is the picker row for the
     * chat's `config:` namespace; when null it is looked up, and a missing config is a failure
     * (the chat stays readable from history). A caller that had to wait looks for the agent itself:
     * it finds the one the other caller started, or tries again when that did not work.
     */
    suspend fun openChat(chat: ChatSummary, entry: ComposerAgentEntry? = null): ReopenResult =
        decideAgent(chat, entry) { start ->
            fun live() = agents.agentFor(chat.id)?.let { ReopenResult.AlreadyLive(it.id) }
            live() ?: when {
                !agents.hasOpened(chat.id) -> start()
                // This phone put the chat on an agent, so the list may only not show it yet.
                agents.refresh() == null -> noAnswer
                else -> live() ?: start()
            }
        } ?: noAnswer

    private val noAnswer = ReopenResult.Failed(null, "The computer did not answer.")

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
    ): T? = holdingRight(chat.id) { decide { startAgentFor(chat, entry) } }.awaitOrNull()

    /** Waits for the right to say which agent [chat] runs on, then starts [work] with it, as [decideAgent] says. */
    private suspend fun <T> holdingRight(chat: SessionId, work: suspend () -> T): Deferred<T> {
        val right = agentRights.computeIfAbsent(chat) { Mutex() }
        right.lock()
        val running = scope.async { work() }
        // Not in the coroutine: one that never ran, because the computer is gone, has to give it back too.
        running.invokeOnCompletion { right.unlock() }
        return running
    }

    private suspend fun startAgentFor(chat: ChatSummary, entry: ComposerAgentEntry?): ReopenResult {
        val config = (entry ?: picker.entryForConfig(chat.agentConfigId))?.config
            ?: return ReopenResult.Failed("agent_missing", "This chat's agent is no longer configured.")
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
        return reopen(spawned.agentId, method, payload, launch ?: LaunchConnectors.None)
    }

    private suspend fun reopen(agentId: AgentId, method: ReopenMethod, payload: SessionReopenPayload, launch: LaunchConnectors): ReopenResult {
        val reply = when (method) {
            ReopenMethod.Resume -> attempt(WsMethods.ResumeSession, payload, CommandId(idFactory()))
            ReopenMethod.Load -> attempt(WsMethods.LoadSession, payload, CommandId(idFactory()))
            ReopenMethod.Local -> return ReopenResult.ReadOnly(agentId)
        }
        val outcome = reply.valueOrNull()
            ?: return ReopenResult.Failed(reply.failureCode(), reply.failureMessage(), spawned = agentId)
        agents.opened(payload.sessionId, agentId)
        picker.seed(payload.sessionId, agentId, outcome.models, outcome.modes, outcome.configOptions)
        // Read before the right to this chat goes back, so the next caller finds the agent.
        agents.refresh()
        return ReopenResult.Reopened(agentId, method, launch)
    }

    /**
     * Applies the picks to a new session; [modeFor] says which mode to set, if any, on one that runs
     * in the given mode. Why the mode was not set, when it was not; the other two may fail without harm.
     */
    private suspend fun applyPicks(
        chatId: SessionId,
        agentId: AgentId,
        modelId: String?,
        configOption: Pair<String, JsonPrimitive>?,
        modeFor: (real: String?) -> String?,
    ): String? {
        val controls = picker.controlsFor(chatId)
        if (modelId != null && controls.value.accepts(modelId)) picker.setModel(chatId, agentId, modelId)
        val real = controls.value.currentModeId
        val modeId = modeFor(real)
        if (modeId != null && modeId != real) {
            val set = picker.setMode(chatId, agentId, modeId)
            if (set is ControlResult.Failed) return set.message.orEmpty()
        }
        // Read again: picking the model can change which options the session has.
        if (configOption != null && controls.value.accepts(configOption)) {
            picker.setConfigOption(chatId, agentId, configOption.first, configOption.second)
        }
        return null
    }

    /**
     * False when the new session already runs the pick or does not offer it. A pick can come from
     * the agent's last chat, and the agent may have dropped that model since.
     */
    private fun SessionControls.accepts(modelId: String): Boolean =
        modelId != currentModelId && (modelChoices.isEmpty() || modelChoices.any { it.first == modelId })

    private fun SessionControls.accepts(pick: Pair<String, JsonPrimitive>): Boolean {
        if (configOptions.isEmpty()) return true
        val option = configOptions.firstOrNull { it.id == pick.first } ?: return false
        return option.currentValue != pick.second && (option.flatOptions.isEmpty() || option.flatOptions.any { it.value == pick.second.content })
    }

    private suspend fun spawn(config: StoredAgentConfig, projectId: ProjectId?, sessionId: SessionId?): Attempt<SpawnOutcome> =
        attempt(
            WsMethods.SpawnAgent,
            SpawnAgentPayload(config = config.toAgentConfig(), projectId = projectId, sessionId = sessionId),
            commandId = CommandId(idFactory()),
        )

    /**
     * A turn ended. Our own turn clears the running flag; any turn end also releases a queue that
     * was waiting on the chat's busy flag (another device's turn, or a `rate_limited` requeue).
     * A premature release only sends early, and the host answers `rate_limited` again.
     */
    private fun onTurnEnded(ended: TurnEnded) {
        val flow = prompts[ended.chatId.value] ?: return
        val current = flow.value
        if (current.running) {
            if (ended.turnId == null || current.turnId == null || ended.turnId == current.turnId) {
                finish(ended.chatId, flow, current.turnId)
            }
        }
        flush(ended.chatId, flow)
    }

    private suspend fun dispatch(
        chatId: SessionId,
        flow: MutableStateFlow<PromptState>,
        agentId: AgentId,
        text: String,
        blocks: PromptBlocks?,
        turn: TurnId,
    ) {
        val payload = if (blocks == null) {
            SendPromptPayload(agentId, chatId, text = text, turnId = turn)
        } else {
            SendPromptPayload(agentId, chatId, content = blocks.wire, turnId = turn, displayContent = blocks.display?.takeIf { it.isNotEmpty() })
        }
        val reply = link.sendPrompt(payload)
        val error = reply.errOrNull()
        if (error != null && isTurnBusy(error)) requeue(chatId, flow, turn, text, blocks) else settle(chatId, flow, turn, reply)
    }

    private fun settle(chatId: SessionId, flow: MutableStateFlow<PromptState>, turn: TurnId, reply: WsResult<SendPromptReply>) {
        if (reply.okOrNull() != null) {
            // The reply arrives when the turn ends, or as a receipt for a resend.
            finish(chatId, flow, turn)
            return
        }
        val error = reply.errOrNull()
        if (error != null) {
            fail(flow, turn, error.code.value, error.message)
            return
        }
        when (reply.requestFailureOrNull()) {
            // The socket journals the command and resends it with the same turn id; a
            // `prompt_complete` in the replay, or `Expired`, settles it.
            RequestFailure.Timeout, RequestFailure.Closed -> Unit
            else -> fail(flow, turn, null, reply.failureText())
        }
    }

    private fun isTurnBusy(error: WsError): Boolean =
        error.code.value == "rate_limited" ||
            error.message.contains(ACP_TURN_IN_PROGRESS) ||
            error.message.contains("prompt turn is already in progress")

    private fun requeue(chatId: SessionId, flow: MutableStateFlow<PromptState>, turn: TurnId, text: String, blocks: PromptBlocks?) {
        val current = flow.value
        if (current.turnId != turn) return
        val head = QueuedPrompt(idFactory(), text, clock(), blocks)
        // Back to the head of the queue; it goes out when the turn that refused it ends
        // (`prompt_complete`), not now: an immediate retry would spin against a busy host.
        flow.value = current.copy(
            running = false,
            turnId = null,
            queued = listOf(head) + current.queued,
        )
    }

    private fun fail(flow: MutableStateFlow<PromptState>, turn: TurnId, code: String?, message: String?) {
        val current = flow.value
        if (current.turnId != turn) return
        flow.value = current.copy(
            running = false,
            turnId = null,
            lastError = PromptError(code, message ?: "The prompt was not sent."),
        )
    }

    /** Clears [turn] and sends the next queued prompt, one at a time. */
    private fun finish(chatId: SessionId, flow: MutableStateFlow<PromptState>, turn: TurnId?) {
        val current = flow.value
        if (turn != null && current.turnId != turn) return
        flow.value = current.copy(running = false, turnId = null)
        flush(chatId, flow)
    }

    private fun flush(chatId: SessionId, flow: MutableStateFlow<PromptState>) {
        val current = flow.value
        if (current.running) return
        val next = current.queued.firstOrNull() ?: return
        val route = current.route as? PromptRoute.Open ?: return
        // Who has the chat now, not who had it when the prompt was queued.
        val agentId = agents.agentFor(chatId)?.id ?: route.agentId ?: return
        val turn = TurnId(idFactory())
        flow.value = current.copy(
            running = true,
            turnId = turn,
            route = PromptRoute.Open(agentId),
            queued = current.queued.drop(1),
            lastError = null,
        )
        scope.launch { dispatch(chatId, flow, agentId, next.text, next.blocks, turn) }
    }

    private fun promptFlow(chatId: SessionId): MutableStateFlow<PromptState> =
        prompts.computeIfAbsent(chatId.value) { MutableStateFlow(PromptState()) }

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
        /** The host's stable code for "a turn is already running" (`prompt-queue-orchestration.ts:15`). */
        const val ACP_TURN_IN_PROGRESS: String = "ACP_TURN_IN_PROGRESS"

        /** `create_session.kind` for a chat with no project. */
        const val KIND_QUICK: String = "quick"

        /** Refusals that mean the host no longer holds the request (`RespondError` and `QuestionRespondError` `wire_code`). */
        private val UNANSWERABLE: Set<String> = setOf("already_resolved", "stale", "duplicate")
    }
}
