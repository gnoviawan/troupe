package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.attachmentSummary
import dev.usetroupe.android.core.data.composer.promptPreviewText
import dev.usetroupe.android.core.data.composer.promptText
import dev.usetroupe.android.core.data.composer.sentAttachments
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SteerOutcome
import dev.usetroupe.android.core.model.SteerPromptPayload
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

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

    /** The files and images its bubble will show. */
    val attachments: List<SentAttachment> get() = sentAttachments(shown)

    /** The blocks its bubble will show. */
    val shown: List<ContentBlock> get() = blocks?.let { it.display ?: it.wire } ?: listOf(ContentBlock.Text(text))

    companion object {
        const val PREVIEW_CHARS: Int = 80
    }
}

/** Where a message the user steered into the running turn stands. */
enum class SteerStage {
    /** Waiting for the host's answer. */
    Sending,

    /** The answer was lost, so it may be in the turn: its `user_steer` or the end of the turn tells. */
    Unconfirmed,

    /** Not in the turn. It goes out as a prompt when the turn ends, before the queue. */
    Returned,

    /** The host cannot say whether it was in the turn that ended. It goes out only when its person says so. */
    Doubt,

    /** The agent took it. Its bubble arrives as `user_steer`. */
    Taken,
}

/** A steered message on its way. Its bubble's key will be [TranscriptFold.steerKey] of the prompt's id. */
data class SteeringPrompt(val prompt: QueuedPrompt, val stage: SteerStage = SteerStage.Sending)

/** Whether a chat's prompts can go out. */
sealed interface PromptRoute {
    /** They go to the agent that has the chat; [agentId] took the last one. */
    data class Open(val agentId: AgentId? = null) : PromptRoute

    /** The chat is on its way to another agent: every prompt waits in the queue. */
    data object Held : PromptRoute

    /** That way ended half done. The queue waits for it to go on, or for the next prompt the user sends. */
    data object Paused : PromptRoute
}

/** One chat's prompt turn, its queue, and what was steered into the turn. */
data class PromptState(
    val running: Boolean = false,
    val turnId: TurnId? = null,
    val route: PromptRoute = PromptRoute.Open(),
    val queued: List<QueuedPrompt> = emptyList(),
    val lastError: PromptError? = null,
    val steering: List<SteeringPrompt> = emptyList(),
) {
    /** The agent that took the last prompt. */
    val agentId: AgentId? get() = (route as? PromptRoute.Open)?.agentId

    /**
     * The way on from a message for [agentId] that did not start a turn of its own. When another device's
     * turn runs, the queue still needs an agent to go to. It never ends a hold or a pause.
     */
    internal fun routeWith(agentId: AgentId): PromptRoute =
        if (!running && route is PromptRoute.Open) PromptRoute.Open(agentId) else route

    /** The state's own "running" or the host's busy flag, for a Stop button that is always honest. */
    fun busy(hostBusy: Boolean): Boolean = running || hostBusy
}

/**
 * A refused prompt: the wire code (`rate_limited`, `agent_auth_required`, ...) and its message. [unsure]: nobody
 * refused it. The connection gave up on it, and the computer can have it all the same. [queued]: the message
 * waits in the queue, so there is nothing to send again.
 */
data class PromptError(val code: String?, val message: String, val unsure: Boolean = false, val queued: Boolean = false)

/** The result of [ChatActions.submit]. */
sealed interface SubmitResult {
    /** Minted a turn id and sent it; the reply arrives when the turn ends. */
    data class Sent(val turnId: TurnId) : SubmitResult

    /** The chat is busy, so the prompt waits for the current turn to end. */
    data class Queued(val id: String, val position: Int) : SubmitResult

    /** Sent into the running turn as steer [id]. */
    data class Steering(val id: String) : SubmitResult

    data class Rejected(val code: String?, val message: String?) : SubmitResult
}

/**
 * Each chat's prompts: the one that runs, the ones that wait for it, and the ones steered into it.
 *
 * - **Send** mints `turnId` and sends it as `command_id` too; the socket journals it and resends
 *   the same turn after a reconnect (protocol.md §4.4). While a turn runs, the prompt waits in
 *   [PromptState.queued]; a `rate_limited` refusal puts it back at the head of the queue.
 * - **Steer** answers `injected` (done), `promptRequired` (no turn runs any more: it goes out as a
 *   prompt) or the error `unsupported` (it goes out next, and the turn is stopped for it), as in
 *   `src/renderer/stores/acp-store/slices/prompt-steer.ts`. A lost answer shows no failure: a steer
 *   the host recorded is done, any other goes out when the turn ends. The queue waits while a
 *   steer's answer is out, so an older message never overtakes it.
 * - **Picks** of a model or a mode come first: the queue waits until the agent has them, and pauses with
 *   the reason when it did not take one.
 * - **Hold** keeps everything in the queue while the chat goes to another agent ([AccountMoves]).
 */
internal class PromptQueue(
    private val link: HostLink,
    private val agents: AgentsRepository,
    private val scope: CoroutineScope,
    private val clock: () -> Long,
    private val idFactory: () -> String,
    turnEnds: Flow<TurnEnded>?,
    private val hostBusy: (SessionId) -> Boolean,
    /** What the host has of the chat, looked up for the message of this steer; null when it could not be asked. */
    private val steerLanded: suspend (chatId: SessionId, steerId: String) -> Recorded?,
    /** Whether the chat shows a pick its agent does not have yet. */
    private val picksPending: (SessionId) -> Boolean,
    /** Waits until the agent has them. Why the next prompt may not go out, when the agent did not take one. */
    private val pickRefusal: suspend (SessionId) -> String?,
) {
    private val chats = ConcurrentMap<String, Chat>()

    init {
        if (turnEnds != null) {
            scope.launch {
                turnEnds.collect { ended -> chats[ended.chatId.value]?.onTurnEnded(ended.turnId) }
            }
        }
    }

    /** One chat's prompt state; the flow is stable per chat. */
    fun state(chatId: SessionId): StateFlow<PromptState> = entry(chatId).state.asStateFlow()

    /**
     * Sends [text], or [blocks] when the prompt carries more than text, or queues it when the chat
     * is busy. A prompt with neither is rejected before any frame goes out. The send itself runs in
     * [scope]: `send_prompt` answers only when the turn ends, so blocking the caller until then
     * would freeze the composer. A caller-minted [turnId] is sent as is, also when the prompt waits in
     * the queue first or comes back into it: the host's echo carries it, so whoever has the message
     * knows it again. What waits since a turn that did not go well goes out before it.
     */
    fun submit(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks? = null, turnId: TurnId? = null): SubmitResult {
        val body = text.trim()
        val wire = blocks?.takeIf { it.wire.isNotEmpty() }
        if (body.isEmpty() && wire == null) return SubmitResult.Rejected("empty_prompt", "Type a message first.")
        val chat = entry(chatId)
        val current = chat.state.value
        val turn = turnId ?: TurnId(idFactory())
        val waits = chat.busy || current.route == PromptRoute.Held
        if (waits || current.queued.isNotEmpty()) {
            val queued = QueuedPrompt(turn.value, body, clock(), wire)
            chat.state.value = current.copy(queued = current.queued + queued, route = if (waits) current.routeWith(agentId) else PromptRoute.Open(agentId))
            if (!waits) chat.flush()
            return SubmitResult.Queued(queued.id, current.queued.size)
        }
        chat.state.value = current.copy(running = true, turnId = turn, route = PromptRoute.Open(agentId), lastError = null)
        scope.launch { chat.dispatch(agentId, body, wire, turn) }
        return SubmitResult.Sent(turn)
    }

    /**
     * Sends a message into the running turn (`steer_prompt`), so the agent reads it without the turn
     * ending. Null when nothing runs, or the chat is held: the message is then a normal prompt.
     * [id] is the caller's name for the message, as the turn id of [submit] is.
     */
    fun steer(chatId: SessionId, agentId: AgentId, text: String, blocks: PromptBlocks? = null, id: TurnId? = null): SubmitResult? {
        val body = text.trim()
        val wire = blocks?.takeIf { it.wire.isNotEmpty() }
        if (body.isEmpty() && wire == null) return SubmitResult.Rejected("empty_prompt", "Type a message first.")
        val chat = entry(chatId)
        if (!chat.busy || chat.state.value.route == PromptRoute.Held) return null
        val item = QueuedPrompt(id?.value ?: idFactory(), body, clock(), wire)
        chat.steer(agentId, item)
        return SubmitResult.Steering(item.id)
    }

    /** [steer] for a message that waits in the queue. */
    fun steerQueued(chatId: SessionId, queuedId: String) {
        val chat = chats[chatId.value] ?: return
        val current = chat.state.value
        if (current.route == PromptRoute.Held) return
        val item = current.queued.firstOrNull { it.id == queuedId } ?: return
        val agentId = current.agentId ?: agents.agentFor(chatId)?.id ?: return
        chat.state.value = current.copy(queued = current.queued - item)
        chat.steer(agentId, item)
    }

    /** [chatId] stopped working. For a chat that is not open this is all there is of another device's turn end. */
    fun idle(chatId: SessionId) {
        chats[chatId.value]?.flush()
    }

    /** Keeps [chatId]'s prompts in the queue while the chat goes to another agent, until [sendFirst], [release] or [pause]. */
    fun hold(chatId: SessionId) {
        entry(chatId).state.update { it.copy(route = PromptRoute.Held) }
    }

    /**
     * The first prompt on the agent [chatId] came to: ahead of the queue, which follows when its turn
     * ends. Answers what the host said. A refused one is not queued, the caller sends it again.
     */
    fun sendFirst(chatId: SessionId, agentId: AgentId, text: String, turnId: TurnId): Deferred<WsResult<SendPromptReply>> {
        val chat = entry(chatId)
        chat.state.update { it.copy(running = true, turnId = turnId, route = PromptRoute.Open(agentId), lastError = null) }
        return scope.async {
            link.sendPrompt(SendPromptPayload(agentId, chatId, text = text, turnId = turnId)).also { chat.answered(turnId, it) }
        }
    }

    /** The chat stays with the agent it has: a held queue goes on. */
    fun release(chatId: SessionId) {
        val chat = entry(chatId)
        if (chat.state.value.route != PromptRoute.Held) return
        chat.state.update { it.copy(route = PromptRoute.Open()) }
        if (!hostBusy(chatId)) chat.flush()
    }

    /** The chat got stuck between two agents: a held queue waits. */
    fun pause(chatId: SessionId) {
        entry(chatId).state.update { if (it.route == PromptRoute.Held) it.copy(route = PromptRoute.Paused) else it }
    }

    /** Removes a queued prompt the user took back, or a steer in [SteerStage.Doubt] that somebody else keeps now. */
    fun cancel(chatId: SessionId, queuedId: String) {
        val flow = chats[chatId.value]?.state ?: return
        flow.value = flow.value.copy(
            queued = flow.value.queued.filterNot { it.id == queuedId },
            steering = flow.value.steering.filterNot { it.prompt.id == queuedId && it.stage == SteerStage.Doubt },
        )
    }

    /**
     * Moves a queued prompt to [toIndex] (`moveQueued`, `PromptQueuePanel.tsx` drag). The queue sends
     * top to bottom, so the head goes next. An unknown id leaves the queue as it is.
     */
    fun move(chatId: SessionId, queuedId: String, toIndex: Int) {
        val flow = chats[chatId.value]?.state ?: return
        val queue = flow.value.queued.toMutableList()
        val from = queue.indexOfFirst { it.id == queuedId }
        if (from < 0) return
        val item = queue.removeAt(from)
        queue.add(toIndex.coerceIn(0, queue.size), item)
        flow.value = flow.value.copy(queued = queue)
    }

    /** `cancel_prompt`: the turn then ends with `prompt_complete` `cancelled`. Queued prompts stay. */
    suspend fun stop(chatId: SessionId): StopResult {
        val current = entry(chatId).state.value
        // A turn of this phone runs where its prompt went, any other one where the chat is.
        val agentId = current.agentId?.takeIf { current.running } ?: agents.agentFor(chatId)?.id ?: run {
            val list = agents.refresh() ?: return StopResult.Failed(null, ChatActions.NO_ANSWER)
            agents.agentFor(chatId, list)?.id
        }
        if (agentId == null) {
            return if (current.running || hostBusy(chatId)) StopResult.Failed(null, "No agent on the computer has this chat.") else StopResult.Idle
        }
        // An agent with nothing to stop answers ok too. So when it is not certain which one works, all that list the chat stop.
        val others = if (current.running) emptyList() else agents.agentsWith(chatId).map { it.id } - agentId
        // At once: a cancel that comes after the turn ended would hit the next message on its way (`cancel_prompt`, `conn.rs`).
        val replies = coroutineScope {
            (listOf(agentId) + others).map { async { link.request(WsMethods.CancelPrompt, AgentSessionPayload(it, chatId)) } }.awaitAll()
        }
        val refused = replies.firstOrNull { it.okOrNull() == null } ?: return StopResult.Stopped
        return StopResult.Failed(refused.errOrNull()?.code?.value, refused.failureText())
    }

    /** Drops what waits and what is on its way, because the chat goes on with another agent. */
    fun clear(chatId: SessionId) {
        chats[chatId.value]?.clear()
    }

    /** [clear] for a chat that is gone. */
    fun forget(chatId: SessionId) {
        chats.remove(chatId.value)?.clear()
    }

    private fun entry(chatId: SessionId): Chat = chats.computeIfAbsent(chatId.value) { Chat(chatId) }

    private inner class Chat(private val id: SessionId) {
        val state = MutableStateFlow(PromptState())

        /** The turn ended while a steer's answer was out; the queue goes on once that settles. */
        private var flushWaits = false

        /** The messages [refuse] put first in the queue, in the order they were sent. */
        private var sentBack = emptyList<String>()

        /** The last turn that was tried once more by itself ([requeue]). */
        private var retried: TurnId? = null

        val busy: Boolean get() = state.value.running || hostBusy(id)

        fun clear() {
            flushWaits = false
            state.value = PromptState()
        }

        /**
         * A turn ended. Our own turn clears the running flag; an end that does not say whose it was is not
         * ours, which has a name. Any turn end also releases a queue that was waiting on the chat's busy
         * flag (another device's turn, or a `rate_limited` requeue).
         * A premature release only sends early, and the host answers `rate_limited` again.
         */
        fun onTurnEnded(turnId: TurnId?) {
            val current = state.value
            if (current.running && (current.turnId == null || turnId == current.turnId)) {
                finish(current.turnId)
            }
            flush()
        }

        suspend fun dispatch(agentId: AgentId, text: String, blocks: PromptBlocks?, turn: TurnId) {
            val payload = if (blocks == null) {
                SendPromptPayload(agentId, id, text = text, turnId = turn)
            } else {
                SendPromptPayload(agentId, id, content = blocks.wire, turnId = turn, displayContent = blocks.display?.takeIf { it.isNotEmpty() })
            }
            val reply = link.sendPrompt(payload)
            val error = reply.errOrNull()
            if (error != null && isTurnBusy(error)) requeue(turn, text, blocks) else answered(turn, reply)
        }

        /** What the host said to the prompt of [turn], other than that it is busy. */
        fun answered(turn: TurnId, reply: WsResult<SendPromptReply>) {
            if (reply.okOrNull() != null) {
                // The reply arrives when the turn ends, or as a receipt for a resend.
                finish(turn)
                return
            }
            val error = reply.errOrNull()
            if (error != null) {
                fail(turn, error.code.value, error.message, unsure = error.code.value in UNCERTAIN)
                return
            }
            when (reply.requestFailureOrNull()) {
                // The socket journals the command and resends it with the same turn id; a
                // `prompt_complete` in the replay, or `Expired`, settles it.
                RequestFailure.Timeout, RequestFailure.Closed -> Unit
                else -> fail(turn, null, reply.failureText(), unsure = true)
            }
        }

        private fun requeue(turn: TurnId, text: String, blocks: PromptBlocks?) {
            val current = state.value
            if (current.turnId != turn) return
            val head = QueuedPrompt(turn.value, text, clock(), blocks)
            // Back to the head of the queue; it goes out when the turn that refused it ends
            // (`prompt_complete`), not now: an immediate retry would spin against a busy host.
            state.value = current.copy(
                running = false,
                turnId = null,
                queued = listOf(head) + current.queued,
            )
            // That turn can have ended before this answer was read. Then no end comes any more, so it tries once by itself.
            if (hostBusy(id) || retried == turn) return
            retried = turn
            scope.launch {
                delay(RETRY_MS)
                if (!busy) flush()
            }
        }

        private fun fail(turn: TurnId, code: String?, message: String?, unsure: Boolean) {
            val current = state.value
            if (current.turnId != turn) return
            state.value = current.copy(
                running = false,
                turnId = null,
                lastError = PromptError(code, message ?: "The prompt was not sent.", unsure),
            )
        }

        /** Clears [turn] and sends the next queued prompt, one at a time. */
        private fun finish(turn: TurnId?) {
            val current = state.value
            if (turn != null && current.turnId != turn) return
            state.value = current.copy(running = false, turnId = null)
            flush()
        }

        fun flush() {
            val current = state.value
            if (current.running) return
            if (current.steering.any { it.stage == SteerStage.Sending }) {
                flushWaits = true
                return
            }
            val lost = current.steering.filter { it.stage == SteerStage.Unconfirmed }
            if (lost.isNotEmpty()) {
                if (!flushWaits) scope.launch { settleLost(lost) }
                flushWaits = true
                return
            }
            if (current.route is PromptRoute.Open && (current.queued.isNotEmpty() || current.steering.any { it.stage == SteerStage.Returned }) && picksPending(id)) {
                if (!flushWaits) scope.launch { settlePicks() }
                flushWaits = true
                return
            }
            flushWaits = false
            val waiting = current.steering.filter { it.stage == SteerStage.Returned }.map { it.prompt } + current.queued
            val rested = current.copy(queued = waiting, steering = current.steering.filter { it.stage == SteerStage.Doubt })
            val next = waiting.firstOrNull()
            // Who has the chat now, not who had it when the prompt was queued.
            val agentId = (current.route as? PromptRoute.Open)?.let { agents.agentFor(id)?.id ?: it.agentId }
            if (next == null || agentId == null) {
                state.value = rested
                return
            }
            val turn = TurnId(next.id)
            state.value = rested.copy(
                running = true,
                turnId = turn,
                route = PromptRoute.Open(agentId),
                queued = waiting.drop(1),
                lastError = null,
            )
            scope.launch { dispatch(agentId, next.text, next.blocks, turn) }
        }

        fun steer(agentId: AgentId, item: QueuedPrompt) {
            val current = state.value
            state.value = current.copy(
                steering = current.steering + SteeringPrompt(item),
                route = current.routeWith(agentId),
                lastError = null,
            )
            scope.launch {
                // A model or a mode picked just now counts for this message too.
                val refusal = if (picksPending(id)) pickRefusal(id) else null
                if (refusal == null) sendSteer(agentId, item) else refuse(item, PromptError(null, refusal, queued = true))
            }
        }

        /** [tapped]: the agent when the message was sent. The chat can have moved while a pick was on its way. */
        private suspend fun sendSteer(tapped: AgentId, item: QueuedPrompt) {
            if (!steers(item.id)) return
            val current = state.value
            if (current.route == PromptRoute.Held) return settle(item.id, SteerStage.Returned)
            val payload = SteerPromptPayload(
                agentId = current.agentId?.takeIf { current.running } ?: agents.agentFor(id)?.id ?: tapped,
                sessionId = id,
                text = item.text.takeIf { item.blocks == null },
                content = item.blocks?.wire,
                steerId = item.id,
            )
            val reply = link.command(WsMethods.SteerPrompt, payload, CommandId(idFactory()))
            if (!steers(item.id)) return
            val outcome = reply.okOrNull()?.outcome
            val error = reply.errOrNull()
            when {
                outcome == SteerOutcome.Injected -> settle(item.id, SteerStage.Taken)
                outcome == SteerOutcome.PromptRequired -> {
                    settle(item.id, SteerStage.Returned)
                    flush()
                }
                error != null && error.code.value == UNSUPPORTED -> {
                    settle(item.id, SteerStage.Returned)
                    // The turn was over, so the message is a turn of its own now, or next in the queue. A stop would hit that turn.
                    if (!steers(item.id)) return
                    // The move that holds the chat ends the turn itself, and may have started the next one by the time of a stop.
                    val stopped = if (state.value.route == PromptRoute.Held) StopResult.Idle else stop(id)
                    if (stopped == StopResult.Idle || !busy) {
                        flush()
                    } else if (stopped is StopResult.Failed && steers(item.id)) {
                        state.update { it.copy(lastError = PromptError(null, "$NOT_STEERED ${stopped.message.orEmpty()}".trim(), queued = true)) }
                    }
                }
                error == null || error.code.value in UNCERTAIN -> settle(item.id, SteerStage.Unconfirmed)
                TranscriptFold.steerKey(item.id) in steerLanded(id, item.id)?.keys.orEmpty() -> settle(item.id, null)
                else -> refuse(item, PromptError(error.code.value, error.message, queued = true))
            }
        }

        private fun steers(steerId: String): Boolean = state.value.steering.any { it.prompt.id == steerId }

        /** Moves a steer to [stage], or takes it off when that is null, and lets a queue that waited for it go on. */
        private fun settle(steerId: String, stage: SteerStage?) {
            val current = state.value
            state.value = current.copy(
                steering = current.steering.mapNotNull { if (it.prompt.id == steerId) stage?.let { to -> it.copy(stage = to) } else it },
            )
            flushIfItWaits()
        }

        private fun flushIfItWaits() {
            if (!flushWaits || state.value.steering.any { it.stage == SteerStage.Sending }) return
            flushWaits = false
            flush()
        }

        private suspend fun settlePicks() {
            val refusal = pickRefusal(id) ?: return flushIfItWaits()
            flushWaits = false
            state.update {
                it.copy(route = if (it.route is PromptRoute.Open) PromptRoute.Paused else it.route, lastError = PromptError(null, refusal, queued = true))
            }
        }

        /** The turn is over, so a steer without an answer is in the chat now or never went in. */
        private suspend fun settleLost(lost: List<SteeringPrompt>) {
            val stages = lost.associate { it.prompt.id to lookedUp(it.prompt.id) }
            val current = state.value
            state.value = current.copy(
                steering = current.steering.mapNotNull {
                    if (it.prompt.id in stages) stages[it.prompt.id]?.let { stage -> it.copy(stage = stage) } else it
                },
            )
            flushIfItWaits()
        }

        /**
         * Asks until the host answers: a steer that is taken for lost by mistake would reach the agent twice.
         * Null when the chat has it.
         */
        private suspend fun lookedUp(steerId: String): SteerStage? {
            while (steers(steerId)) {
                val there = steerLanded(id, steerId)
                when {
                    there == null -> delay(ASK_AGAIN_MS)
                    TranscriptFold.steerKey(steerId) in there.keys -> return null
                    else -> return if (there.known) SteerStage.Returned else SteerStage.Doubt
                }
            }
            return SteerStage.Returned
        }

        /** The host refused the steer: the message waits first in the queue, after those refused before it, and nothing goes out by itself. */
        private fun refuse(item: QueuedPrompt, error: PromptError) {
            if (!steers(item.id)) return
            val current = state.value
            val before = current.queued.takeWhile { it.id in sentBack }
            sentBack = before.map { it.id } + item.id
            state.value = current.copy(
                steering = current.steering.filterNot { it.prompt.id == item.id },
                queued = before + item + current.queued.drop(before.size),
                lastError = error,
            )
            // Unless another steer of the ended turn still has to go out.
            if (state.value.steering.any { it.stage != SteerStage.Taken }) flushIfItWaits() else flushWaits = false
        }
    }

    private fun isTurnBusy(error: WsError): Boolean =
        error.code.value == "rate_limited" ||
            error.message.contains(ACP_TURN_IN_PROGRESS) ||
            error.message.contains("prompt turn is already in progress")

    private companion object {
        /** The host's stable code for "a turn is already running" (`prompt-queue-orchestration.ts:15`). */
        const val ACP_TURN_IN_PROGRESS = "ACP_TURN_IN_PROGRESS"

        const val UNSUPPORTED = "unsupported"

        const val NOT_STEERED = "This agent takes no message while it works, and it could not be stopped. The message goes out when the agent is done."

        const val ASK_AGAIN_MS = 3_000L

        const val RETRY_MS = 1_000L

        /** Answers after which the message may still be in the chat (`isOutcomeUncertainError`, `lib/acp-transport/types.ts`). */
        val UNCERTAIN = setOf("timeout", "closed", "agent_crashed", "unauthorized", "outcome_unknown", "command_in_progress")
    }
}
