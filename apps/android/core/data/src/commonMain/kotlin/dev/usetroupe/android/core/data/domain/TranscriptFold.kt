package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.composer.wireBlocksToDisplay
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AvailableCommand
import dev.usetroupe.android.core.model.ChunkRole
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ElicitationField
import dev.usetroupe.android.core.model.ElicitationFieldKind
import dev.usetroupe.android.core.model.ElicitationMode
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.TitleChange
import dev.usetroupe.android.core.model.ToolCall
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolCallUpdate
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.TurnId
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull

/**
 * Folds one chat's log into a [TranscriptModel]. Pure: no connection, no clock, no storage, so a
 * recorded event sequence always produces the same model (the golden tests feed the contract
 * fixtures through here). A live caller passes the arrival time it read from its own clock.
 *
 * The rules, and where they come from:
 * - `user_prompt` starts a turn; its bubble id is `turn:<turnId>` (`src-tauri/src/web/prompt_turn.rs:298`).
 * - `user_steer` adds a bubble `steer:<steerId>` to the running turn and leaves the turn's state alone
 *   (`src-tauri/src/acp/session_payload.rs`).
 * - `message_chunk` with one `messageId` appends to one bubble; `role` picks visible text from
 *   `thought`. A non-empty `parentToolCallId` is subagent text, attached to its dispatch card
 *   (`apps/rune/crates/model/src/acp/transcript.rs:450-456`).
 * - `tool_call` creates a card keyed by `toolCallId`; `tool_call_update` merges into it and keeps
 *   its first seq; `content` replaces the whole list (`ACP/tool_call.rs:184-275`). A live diff
 *   carries no stat, so the line counts are computed from `oldText`/`newText`.
 * - `plan_update` newest wins, empty entries remove the card. A history page carries the newest
 *   plan and usage too ([withReports]).
 * - `prompt_complete` ends the turn, is idempotent by `turnId`, and its `error` is the turn's error
 *   (`src-tauri/src/acp/events.rs:816-849`).
 * - `session_info_update`'s title is tri-state; `local_title_generated` is the durable title.
 * - `permission_request` adds a card, `permission_resolved` closes it everywhere
 *   (`src-tauri/src/web/sink/tickets.rs:23-34`), and `prompt_complete` drops the waiting ones of
 *   the agent whose turn ended.
 * - `question_request` adds a question, `question_cancelled` withdraws it, and `prompt_complete`
 *   drops the questions of the agent whose turn ended. A question answered on another device sends
 *   no event: the next pending list drops it ([restoreQuestions]).
 * - `elicitation_request` adds an elicitation the same way, and `prompt_complete` drops those of
 *   the agent whose turn ended. No event says one was answered or withdrawn: the next pending list
 *   drops it ([restoreElicitations], `src-tauri/src/web/permissions/elicitations.rs`).
 * - `agent_working` is busy outside a turn; `agent_error` is non-fatal.
 *
 * - `usage_update` replaces the context usage; a report without tokens leaves it (`_onUsageUpdate`,
 *   `acp-store/slices/transcript.ts`).
 * - `commands_update` replaces the slash-command list the composer's `/` menu offers.
 * - `agent_switch` adds the marker once, by key or by content ([SwitchChain.upsert]); a handoff
 *   `user_prompt` shows only the user's draft, and a summary-only one is a boundary with no text
 *   (`src-tauri/src/acp/session_payload.rs` `fold_session_records`).
 *
 * Events this model does not draw (`models_update`, `mode_update`, `config_options_update`,
 * `session_created`, unknown and malformed payloads) are ignored here;
 * [PickerRepository] owns the first three.
 */
object TranscriptFold {
    /**
     * Applies one event at log [seq] (`0` for non-log events). A replayed event folds to the
     * same model it produced the first time: user bubbles are deduped by key, chunks append to
     * the open bubble, cards merge, and a `prompt_complete` for a finished turn is a no-op.
     *
     * [atMs] is when a live event arrived, in epoch ms, or `0` for a replay. A new item takes it
     * as its stamp; an item the event only extends keeps the stamp it has.
     */
    fun apply(model: TranscriptModel, seq: Long, event: SessionEvent, atMs: Long = 0): TranscriptModel {
        val items = model.items.toMutableList()
        var next = model
        when (event) {
            is SessionEvent.UserPrompt -> {
                val key = event.turnId?.let { "turn:${it.value}" } ?: "user:seq-$seq"
                if (items.none { it.key == key }) {
                    closeStreams(items)
                    val draft = SwitchChain.displayBlocks(event.content)
                    val shown = wireBlocksToDisplay(draft)
                    items.add(
                        TranscriptItem.UserMessage(
                            key = key,
                            seq = seq,
                            turnId = event.turnId,
                            blocks = shown.blocks,
                            text = shown.text,
                            atMs = atMs,
                            handoffBoundary = draft.isEmpty() && event.content.isNotEmpty(),
                            skillPaths = shown.skillPaths,
                        ),
                    )
                }
                next = next.copy(
                    agentId = next.agentId ?: event.agentId,
                    openTurn = event.turnId,
                    agentWorking = false,
                    lastError = null,
                    stopped = false,
                    installEnded = null,
                )
            }

            is SessionEvent.UserSteered -> {
                val key = steerKey(event.steerId?.ifEmpty { null } ?: "seq-$seq")
                val shown = wireBlocksToDisplay(event.content)
                if (shown.blocks.isNotEmpty() && items.none { it.key == key }) {
                    closeStreams(items)
                    items.add(
                        TranscriptItem.UserMessage(
                            key = key,
                            seq = seq,
                            turnId = null,
                            blocks = shown.blocks,
                            text = shown.text,
                            atMs = atMs,
                            skillPaths = shown.skillPaths,
                            steered = true,
                        ),
                    )
                }
                next = next.copy(agentId = next.agentId ?: event.agentId)
            }

            is SessionEvent.UsageUpdated -> next = next.withUsage(seq, event.used, event.size, event.cost)

            is SessionEvent.MessageChunk -> next = applyChunk(next, items, seq, event, atMs)

            is SessionEvent.ToolCallStarted -> {
                closeStreams(items)
                upsertTool(items, toolItem(seq, event.toolCall, atMs), atMs)
            }

            is SessionEvent.ToolCallUpdated -> {
                val id = event.update.toolCallId ?: return next.recompute()
                closeStreams(items)
                val index = items.indexOfFirst { it is TranscriptItem.ToolCall && it.toolCallId == id }
                if (index >= 0) {
                    val current = items[index] as TranscriptItem.ToolCall
                    items[index] = mergeTool(current, event.update, atMs)
                } else {
                    items.add(placeholderTool(seq, id, event.update, atMs))
                }
            }

            is SessionEvent.PlanUpdated -> if (!isOlderReport(seq, next.planSeq)) {
                closeStreams(items)
                items.putPlan(seq, event.plan.entries)
                next = next.copy(planSeq = maxOf(next.planSeq, seq))
            }

            is SessionEvent.PromptCompleted -> {
                closeStreams(items)
                // The host releases a turn's tickets when it ends, without a word (`web/sink/tickets.rs` `release_turn_tickets`).
                items.removeAll { it is TranscriptItem.Permission && it.answeredBy == null && it.card.agentId == event.agentId }
                val ended = event.turnId
                next = next.copy(
                    openTurn = if (ended == null || next.openTurn == ended) null else next.openTurn,
                    completedTurns = ended?.let { next.completedTurns + it } ?: next.completedTurns,
                    lastError = event.error?.let { TranscriptError(it.message, it.code, it.providerCode) },
                    stopped = event.stopReason == StopReason.Cancelled,
                    pendingQuestions = next.pendingQuestions.filter { it.agentId != event.agentId },
                    pendingElicitations = next.pendingElicitations.filter { it.agentId != event.agentId },
                    pendingInstalls = next.pendingInstalls.filter { it.agentId != event.agentId },
                    restoredPermissions = next.restoredPermissions.filter { it.agentId != event.agentId },
                )
            }

            is SessionEvent.SessionInfoUpdated -> next = applyInfo(next, event)

            is SessionEvent.LocalTitleGenerated -> next = next.copy(title = event.title)

            is SessionEvent.AgentWorking -> next = next.copy(
                agentId = next.agentId ?: event.agentId,
                agentWorking = event.working,
            )

            is SessionEvent.BackgroundCommandsUpdated -> {
                val heard = HeldBackgroundCommands(event.agentId, event.revision, event.commands)
                next = next.copy(backgroundCommands = next.backgroundCommands?.newer(heard) ?: heard)
            }

            is SessionEvent.CommandsUpdated -> next = next.copy(commands = event.availableCommands)

            is SessionEvent.AgentError -> {
                items.add(
                    TranscriptItem.Error(
                        key = "error:$seq",
                        seq = seq,
                        message = event.message,
                        code = event.code,
                        providerCode = event.providerCode,
                    ),
                )
                next = next.copy(lastError = TranscriptError(event.message, event.code, event.providerCode))
            }

            is SessionEvent.PermissionRequested -> {
                val key = "perm:${event.requestId}"
                val card = permissionCard(event, seq)
                val index = items.indexOfFirst { it is TranscriptItem.Permission && it.card.requestId == event.requestId }
                if (index >= 0) {
                    items[index] = TranscriptItem.Permission(key = key, seq = seq, card = card)
                } else {
                    items.add(TranscriptItem.Permission(key = key, seq = seq, card = card))
                }
            }

            is SessionEvent.PermissionResolved -> {
                if (next.restoredPermissions.any { it.requestId == event.requestId }) {
                    next = next.copy(restoredPermissions = next.restoredPermissions.filter { it.requestId != event.requestId })
                }
                val index = items.indexOfFirst {
                    it is TranscriptItem.Permission && it.card.requestId == event.requestId
                }
                if (index >= 0) {
                    val current = items[index] as TranscriptItem.Permission
                    items[index] = current.copy(answeredBy = event.answeredBy ?: "another device")
                }
            }

            is SessionEvent.QuestionRequested -> {
                val card = questionCard(event, seq)
                val known = next.pendingQuestions.indexOfFirst { it.questionId == card.questionId }
                next = next.copy(
                    pendingQuestions = if (known < 0) {
                        next.pendingQuestions + card
                    } else {
                        next.pendingQuestions.toMutableList().also { it[known] = card }
                    },
                )
            }

            is SessionEvent.QuestionCancelled -> next = next.withoutQuestion(event.questionId)

            is SessionEvent.ElicitationRequested -> {
                val card = elicitationCard(event, seq)
                val known = next.pendingElicitations.indexOfFirst { it.requestId == card.requestId }
                next = next.copy(
                    pendingElicitations = if (known < 0) {
                        next.pendingElicitations + card
                    } else {
                        next.pendingElicitations.toMutableList().also { it[known] = card }
                    },
                )
            }

            is SessionEvent.InstallRequested -> next = next.copy(pendingInstalls = next.pendingInstalls.upsert(installCard(event)))

            is SessionEvent.InstallResolved -> next = next.copy(
                pendingInstalls = next.pendingInstalls.filter { it.requestId != event.requestId },
                installEnded = installEnded(event),
            )

            is SessionEvent.SessionCreated -> next = next.copy(agentId = next.agentId ?: event.agentId)

            is SessionEvent.AgentSwitched -> {
                closeStreams(items)
                val marker = SwitchMarker(
                    key = "switch:seq-$seq",
                    seq = seq,
                    fromConfigId = event.fromConfigId,
                    toConfigId = event.toConfigId,
                    newSessionId = event.newSessionId,
                    summaryText = event.summaryText,
                    atMs = atMs,
                )
                next = next.copy(switches = SwitchChain.upsert(next.switches, marker))
            }

            else -> Unit
        }
        return next.copy(items = items.toList(), lastSeq = maxOf(next.lastSeq, seq)).recompute()
    }

    /**
     * The host's pending list as of [throughSeq] (a `subscribe` reply or a snapshot) replaces the
     * questions it covers: one raised at or before [throughSeq] that the list leaves out was
     * answered or released, and one that arrived live after it stays (`dropUnlisted`,
     * `stores/acp-store/pending-permission-sync.ts`).
     */
    fun restoreQuestions(model: TranscriptModel, listed: List<SessionEvent.QuestionRequested>, throughSeq: Long): TranscriptModel {
        val known = model.pendingQuestions.associateBy { it.questionId }
        val restored = listed.map { questionCard(it, known[it.questionId]?.seq ?: 0) }
        val ids = restored.mapTo(HashSet()) { it.questionId }
        val later = model.pendingQuestions.filter { it.seq > throughSeq && it.questionId !in ids }
        return model.copy(pendingQuestions = restored + later).recompute()
    }

    /** This device's answer landed, or the host no longer holds the question: it leaves the model. */
    fun settleQuestion(model: TranscriptModel, questionId: String): TranscriptModel = model.withoutQuestion(questionId).recompute()

    private fun TranscriptModel.withoutQuestion(questionId: String): TranscriptModel =
        copy(pendingQuestions = pendingQuestions.filter { it.questionId != questionId })

    private fun questionCard(event: SessionEvent.QuestionRequested, seq: Long) = QuestionCard(
        questionId = event.questionId,
        sessionId = event.sessionId,
        agentId = event.agentId,
        question = event.question,
        options = event.options,
        allowFreeText = event.allowFreeText == true,
        multiSelect = event.allowsSeveral,
        seq = seq,
    )

    /**
     * The host's pending elicitations as of [throughSeq] replace the ones it covers, by the rule
     * [restoreQuestions] follows: one raised at or before [throughSeq] that the list leaves out was
     * answered or released, and one that arrived live after it stays.
     */
    fun restoreElicitations(
        model: TranscriptModel,
        listed: List<SessionEvent.ElicitationRequested>,
        throughSeq: Long,
    ): TranscriptModel {
        val known = model.pendingElicitations.associateBy { it.requestId }
        val restored = listed.map { elicitationCard(it, known[it.requestId]?.seq ?: 0) }
        val ids = restored.mapTo(HashSet()) { it.requestId }
        val later = model.pendingElicitations.filter { it.seq > throughSeq && it.requestId !in ids }
        return model.copy(pendingElicitations = restored + later).recompute()
    }

    /**
     * The host's pending install requests replace the [known] ones: none is in the log. One that is
     * gone from the list ended unseen, and that has to be said or its card is just gone.
     */
    fun restoreInstalls(
        model: TranscriptModel,
        listed: List<SessionEvent.InstallRequested>,
        known: List<InstallCard> = model.pendingInstalls,
    ): TranscriptModel {
        val open = listed.mapTo(HashSet()) { it.requestId }
        val unseen = known.lastOrNull { it.requestId !in open && it.requestId != model.installEnded?.requestId }
            ?.let { InstallEnded(it.requestId, InstallEnded.UNSEEN, it.title, connectorId = null, nextSteps = emptyList(), signInNeeded = false) }
        return model.copy(pendingInstalls = listed.map(::installCard), installEnded = unseen ?: model.installEnded).recompute()
    }

    /** The host no longer holds the install request: it leaves the model. */
    fun settleInstall(model: TranscriptModel, requestId: String): TranscriptModel =
        model.copy(pendingInstalls = model.pendingInstalls.filter { it.requestId != requestId }).recompute()

    private fun List<InstallCard>.upsert(card: InstallCard): List<InstallCard> =
        if (any { it.requestId == card.requestId }) map { if (it.requestId == card.requestId) card else it } else this + card

    private fun installCard(event: SessionEvent.InstallRequested): InstallCard {
        val view = event.consent
        val planId = event.planId
        val digest = event.launchDigest
        return InstallCard(
            requestId = event.requestId,
            sessionId = event.sessionId,
            agentId = event.agentId,
            name = event.name,
            title = event.title,
            transport = event.transport,
            fields = event.form.fields,
            review = if (view != null && planId != null && digest != null) InstallCardReview(view, planId, digest) else null,
            error = event.error,
        )
    }

    private fun installEnded(event: SessionEvent.InstallResolved): InstallEnded? = when (event.outcome) {
        "declined", "cancelled" -> null
        else -> InstallEnded(event.requestId, event.outcome, event.name, event.serverId, event.nextSteps, event.oauth)
    }

    /**
     * The host's pending permission requests for the chat replace the restored ones: a request the
     * log already folded stays an item, and one the log lacks (raised before the chat opened, or
     * a host ticket) becomes a card. The PWA restores the same list on subscribe.
     */
    fun restorePermissions(model: TranscriptModel, listed: List<SessionEvent.PermissionRequested>): TranscriptModel {
        val cards = listed.map { permissionCard(it, seq = 0) }
        if (cards == model.restoredPermissions) return model
        return model.copy(restoredPermissions = cards).recompute()
    }

    /** Drops the waiting cards that are not [listed]: they ended unseen, and the log does not carry that. */
    fun dropSettledPermissions(model: TranscriptModel, listed: List<SessionEvent.PermissionRequested>): TranscriptModel {
        val waiting = listed.mapTo(HashSet()) { it.requestId }
        val kept = model.items.filterNot { it is TranscriptItem.Permission && it.answeredBy == null && it.card.requestId !in waiting }
        return if (kept.size == model.items.size) model else model.copy(items = kept).recompute()
    }

    /** The host no longer holds the permission request: its card leaves the model. */
    fun settlePermission(model: TranscriptModel, requestId: String): TranscriptModel = model.copy(
        items = model.items.filterNot { it is TranscriptItem.Permission && it.answeredBy == null && it.card.requestId == requestId },
        restoredPermissions = model.restoredPermissions.filter { it.requestId != requestId },
    ).recompute()

    private fun permissionCard(event: SessionEvent.PermissionRequested, seq: Long) = PermissionCard(
        requestId = event.requestId,
        sessionId = event.sessionId,
        agentId = event.agentId,
        title = event.toolCall.title ?: event.toolCall.kind?.value.orEmpty(),
        kind = event.toolCall.kind ?: ToolKind.Other,
        toolCallId = event.toolCall.toolCallId,
        options = event.options,
        turnId = event.turnId,
        seq = seq,
        plan = planToStart(event.toolCall),
    )

    /** A request to leave plan mode carries the plan as its input. One to enter it has none. */
    private fun planToStart(call: ToolCallUpdate): String? {
        if (call.kind != ToolKind.SwitchMode) return null
        val plan = (call.rawInput as? JsonObject)?.get("plan") as? JsonPrimitive ?: return null
        return plan.content.takeIf { plan.isString && it.isNotBlank() }
    }

    /** This device's answer landed: the elicitation leaves the model. */
    fun settleElicitation(model: TranscriptModel, requestId: String): TranscriptModel =
        model.copy(pendingElicitations = model.pendingElicitations.filter { it.requestId != requestId }).recompute()

    /**
     * A URL request with its URL is a link to open; anything else, a mode this app does not know
     * included, reads as a form with the fields it carries, so the user can still answer or decline.
     */
    private fun elicitationCard(event: SessionEvent.ElicitationRequested, seq: Long) = ElicitationCard(
        requestId = event.requestId,
        sessionId = event.sessionId,
        agentId = event.agentId,
        message = event.message,
        ask = event.url?.takeIf { event.mode == ElicitationMode.Url }?.let { ElicitationAsk.Url(it) }
            ?: ElicitationAsk.Form(event.fields.map { formField(it) }, event.allowOther),
        seq = seq,
    )

    private fun formField(field: ElicitationField) = FormField(
        name = field.name,
        kind = FORM_FIELD_KINDS[field.kind] ?: FormFieldKind.Unknown,
        required = field.required,
        title = field.title,
        description = field.description,
        options = field.options,
    )

    private val FORM_FIELD_KINDS: Map<ElicitationFieldKind, FormFieldKind> = mapOf(
        ElicitationFieldKind.Text to FormFieldKind.Text,
        ElicitationFieldKind.Number to FormFieldKind.Number,
        ElicitationFieldKind.Integer to FormFieldKind.Integer,
        ElicitationFieldKind.Bool to FormFieldKind.Bool,
        ElicitationFieldKind.Choice to FormFieldKind.Choice,
        ElicitationFieldKind.MultiChoice to FormFieldKind.MultiChoice,
    )

    /** Folds a batch in log order. */
    fun applyAll(model: TranscriptModel, events: Iterable<Pair<Long, SessionEvent>>): TranscriptModel {
        var next = model
        for ((seq, event) in events) next = apply(next, seq, event)
        return next
    }

    /**
     * A `subscribe` snapshot: **replace** the transcript with [events] (protocol.md §4.3). The
     * new cursor is `(logEpoch, watermark)`; `headSeq` is the replay frontier the next batch is
     * judged against by the socket.
     */
    fun fromSnapshot(
        model: TranscriptModel,
        logEpoch: String?,
        watermark: Long,
        events: List<Pair<Long, SessionEvent>>,
    ): TranscriptModel {
        // The earlier session drawn above the chat is not in this chat's log: it stays.
        val fresh = model.copy(
            items = model.items.filter { it.spliced },
            switches = model.switches.filter { it.key.startsWith(SwitchChain.SPLICE_PREFIX) },
            completedTurns = emptySet(),
            openTurn = null,
            agentWorking = false,
            pendingQuestions = emptyList(),
            pendingElicitations = emptyList(),
            pendingInstalls = emptyList(),
            lastError = null,
            notices = emptyList(),
            lastSeq = 0,
            usageSeq = 0,
            planSeq = 0,
            logEpoch = logEpoch,
            gone = false,
            fromCache = false,
        )
        val folded = applyAll(fresh, events)
        return folded.copy(items = keepStamps(model.items, folded.items), lastSeq = maxOf(watermark, folded.lastSeq))
    }

    /** A replay rebuilds items the model already stamped: they keep their stamps, matched by key. */
    private fun keepStamps(before: List<TranscriptItem>, after: List<TranscriptItem>): List<TranscriptItem> {
        val known = before.associateBy { it.key }
        if (known.isEmpty()) return after
        return after.map { item ->
            when (val old = known[item.key]) {
                null -> item
                else -> item.withStampsOf(old)
            }
        }
    }

    private fun TranscriptItem.withStampsOf(old: TranscriptItem): TranscriptItem = when {
        this is TranscriptItem.UserMessage && old is TranscriptItem.UserMessage -> copy(atMs = old.atMs)
        this is TranscriptItem.AssistantText && old is TranscriptItem.AssistantText -> copy(atMs = old.atMs)
        this is TranscriptItem.Thought && old is TranscriptItem.Thought -> copy(atMs = old.atMs)
        this is TranscriptItem.ToolCall && old is TranscriptItem.ToolCall -> copy(atMs = old.atMs, endedAtMs = old.endedAtMs)
        else -> this
    }

    /**
     * A restored history page (`get_session_payload_tail` / `_before`): messages and the
     * path-level tool summaries, interleaved by seq. Restored cards carry the host's diff stat,
     * never diff text (`session_payload.rs:26-48`), and a restored chat has no permission cards:
     * those come from the `subscribe` pending list. A summary-only handoff row is a boundary
     * (`handoffBoundary`), and the page's agent-switch markers sit beside the items.
     */
    fun fromHistory(
        chatId: SessionId,
        payload: MaterializedSessionPayload,
        agentId: AgentId? = payload.metadata.agentId,
    ): TranscriptModel {
        val meta = payload.metadata
        val rows = ArrayList<Pair<Long, Int>>()
        val items = ArrayList<TranscriptItem>()
        for (message in payload.messages) {
            val key = message.id.ifBlank { "${message.role.value}:${message.seq}" }
            val item = when (message.role) {
                ChunkRole.User -> {
                    val shown = wireBlocksToDisplay(message.blocks)
                    TranscriptItem.UserMessage(
                        key = key,
                        seq = message.seq,
                        turnId = message.id.removePrefix("turn:").takeIf { message.id.startsWith("turn:") }?.let(::TurnId),
                        blocks = shown.blocks,
                        text = shown.text,
                        atMs = message.timestamp,
                        handoffBoundary = message.handoffBoundary,
                        skillPaths = shown.skillPaths,
                        steered = message.steered,
                    )
                }
                ChunkRole.Thought -> TranscriptItem.Thought(
                    key = key,
                    seq = message.seq,
                    messageId = key,
                    text = message.blocks.blockText(),
                    streaming = false,
                    atMs = message.timestamp,
                )
                else -> TranscriptItem.AssistantText(
                    key = key,
                    seq = message.seq,
                    messageId = key,
                    text = message.blocks.wordsOnly(),
                    streaming = false,
                    atMs = message.timestamp,
                    media = message.blocks.filter { it !is ContentBlock.Text },
                )
            }
            rows.add(message.seq to items.size)
            items.add(item)
        }
        for (summary in payload.toolCalls.orEmpty()) {
            rows.add(
                summary.seq to items.size,
            )
            items.add(
                TranscriptItem.ToolCall(
                    key = "tool:${summary.toolCallId}",
                    seq = summary.seq,
                    toolCallId = summary.toolCallId,
                    title = summary.title ?: summary.kind.value,
                    kind = summary.kind,
                    status = summary.status ?: ToolCallStatus.Completed,
                    locations = summary.locations.orEmpty(),
                    added = summary.diffStat?.added ?: 0,
                    removed = summary.diffStat?.removed ?: 0,
                    restored = summary.restoredSummary,
                    meta = summary.meta,
                    atMs = summary.timestamp,
                ),
            )
        }
        // Stable by seq: a message and a card that share a seq keep the order the host wrote them.
        val ordered = rows.withIndex().sortedBy { (_, row) -> row.first }.map { (_, row) -> items[row.second] }
        val lastError = meta.lastTurnError?.let {
            TranscriptError(it.message ?: it.stopReason.value, it.code, it.providerCode)
        }
        return TranscriptModel(
            chatId = chatId,
            agentId = agentId,
            title = meta.title?.takeUnless { it.isBlank() || it == UNTITLED },
            items = ordered,
            lastError = lastError,
            // Only the last prompt can be open. Its end comes after [lastSeq], so the stream still brings it.
            openTurn = if (meta.turnActive == true) ordered.filterIsInstance<TranscriptItem.UserMessage>().lastOrNull { !it.steered }?.turnId else null,
            lastSeq = meta.lastSeq,
            logEpoch = meta.logEpoch,
            hasOlder = payload.exhausted != true,
            fromCache = false,
            commands = payload.restoredCommands(),
            continuedFrom = meta.continuedFrom,
            switches = payload.switches.orEmpty().map(SwitchChain::marker),
        ).recompute()
    }

    /**
     * [items] with an older [page] in front. A tail carries the file changes made before its first
     * message as bare summaries. They are placed by seq among the page's rows, and the page's own
     * card for the same call replaces the summary. A repeated page adds nothing.
     */
    fun prependPage(items: List<TranscriptItem>, page: List<TranscriptItem>): List<TranscriptItem> {
        val pageKeys = page.mapTo(HashSet()) { it.key }
        val early = items.takeWhile { !it.isMessage }
        val keptEarly = early.filterNot { it is TranscriptItem.ToolCall && it.restored && it.key in pageKeys }
        val rest = items.drop(early.size)
        val known = HashSet<String>()
        (keptEarly + rest).mapTo(known) { it.key }
        return (page.filter { it.key !in known } + keptEarly).sortedBy { it.seq } + rest
    }

    /**
     * The restored slash commands: `commands` is the newest `commands_update` record's raw
     * `availableCommands` (`session_payload.rs` `CommandList`). A list that does not parse reads
     * as unknown rather than failing the whole page.
     */
    private fun MaterializedSessionPayload.restoredCommands(): List<AvailableCommand>? {
        val raw = commands ?: return null
        return runCatching { TroupeJson.decodeFromJsonElement(ListSerializer(AvailableCommand.serializer()), raw) }.getOrNull()
    }

    /** The key of a steered message's bubble, before and after the host echoes it (`session_payload.rs`). */
    fun steerKey(steerId: String): String = "steer:$steerId"

    /** The title the host uses for a chat nobody named (`session_payload.rs`). */
    const val UNTITLED: String = "Untitled Chat"

    // ---- event helpers -----------------------------------------------------------------------

    private fun applyChunk(
        model: TranscriptModel,
        items: MutableList<TranscriptItem>,
        seq: Long,
        event: SessionEvent.MessageChunk,
        atMs: Long,
    ): TranscriptModel {
        val text = listOf(event.content).blockText()
        val parent = event.parentToolCallId?.takeIf { it.isNotBlank() }
        if (parent != null) {
            val index = items.indexOfFirst { it is TranscriptItem.ToolCall && it.toolCallId == parent }
            if (index >= 0) {
                val card = items[index] as TranscriptItem.ToolCall
                items[index] = card.copy(subagentText = (card.subagentText.orEmpty() + text).ifBlank { text })
            } else {
                items.add(
                    TranscriptItem.AssistantText(
                        key = "sub:$parent:${event.messageId ?: seq}",
                        seq = seq,
                        messageId = event.messageId,
                        text = text,
                        streaming = true,
                        atMs = atMs,
                    ),
                )
            }
            return model.copy(agentId = model.agentId ?: event.agentId)
        }
        val role = event.role
        if (role == ChunkRole.User) {
            val key = event.messageId?.let { "chunk-user:$it" } ?: "chunk-user:$seq"
            val shown = wireBlocksToDisplay(listOf(event.content))
            if (shown.blocks.isNotEmpty() && items.none { it.key == key }) {
                closeStreams(items)
                items.add(
                    TranscriptItem.UserMessage(
                        key = key,
                        seq = seq,
                        turnId = null,
                        blocks = shown.blocks,
                        text = shown.text,
                        atMs = atMs,
                        skillPaths = shown.skillPaths,
                    ),
                )
            }
            return model.copy(agentId = model.agentId ?: event.agentId)
        }
        val thought = role == ChunkRole.Thought
        val media = if (thought || event.content is ContentBlock.Text) emptyList() else listOf(event.content)
        // What is drawn as an attachment does not stand in the words too.
        val words = if (media.isEmpty()) text else ""
        val messageId = event.messageId
        val key = when {
            messageId != null -> messageKey(items, "msg:${role.value}:$messageId")
            thought -> (items.lastOrNull() as? TranscriptItem.Thought)
                ?.takeIf { it.streaming }?.key ?: "msg:thought:$seq"
            else -> (items.lastOrNull() as? TranscriptItem.AssistantText)
                ?.takeIf { it.streaming }?.key ?: "msg:${role.value}:$seq"
        }
        val index = items.indexOfFirst { it.key == key }
        var appended = index >= 0
        if (index >= 0) {
            when (val current = items[index]) {
                is TranscriptItem.AssistantText -> if (!thought) {
                    items[index] = current.copy(text = current.text + words, streaming = true, media = current.media + media)
                } else {
                    appended = false
                }
                is TranscriptItem.Thought -> if (thought) {
                    items[index] = current.copy(text = current.text + text, streaming = true)
                } else {
                    appended = false
                }
                else -> appended = false
            }
        }
        if (!appended) {
            closeStreams(items)
            items.add(
                if (thought) {
                    TranscriptItem.Thought(key, seq, messageId, text, streaming = true, atMs = atMs)
                } else {
                    TranscriptItem.AssistantText(key, seq, messageId, words, streaming = true, atMs = atMs, media = media)
                },
            )
        } else {
            // One bubble streams at a time: a different key closed the previous one.
            for (i in items.indices) {
                val item = items[i]
                if (item.key == key) continue
                when (item) {
                    is TranscriptItem.AssistantText -> if (item.streaming) items[i] = item.copy(streaming = false)
                    is TranscriptItem.Thought -> if (item.streaming) items[i] = item.copy(streaming = false)
                    else -> Unit
                }
            }
        }
        return model.copy(agentId = model.agentId ?: event.agentId)
    }

    /** What the agent goes on to write under one message id after a steer is a bubble of its own, as in the host's history. */
    private fun messageKey(items: List<TranscriptItem>, key: String): String {
        val steer = items.indexOfLast { it is TranscriptItem.UserMessage && it.steered }
        if (steer < 0) return key
        val before = items.indexOfFirst { it.key == key }
        val again = "$key/${items[steer].key}"
        return if (before in 0 until steer || items.any { it.key == again }) again else key
    }

    private fun closeStreams(items: MutableList<TranscriptItem>) {
        for (i in items.indices) {
            when (val item = items[i]) {
                is TranscriptItem.AssistantText -> if (item.streaming) items[i] = item.copy(streaming = false)
                is TranscriptItem.Thought -> if (item.streaming) items[i] = item.copy(streaming = false)
                else -> Unit
            }
        }
    }

    private fun toolItem(seq: Long, tool: ToolCall, atMs: Long): TranscriptItem.ToolCall {
        val diffs = tool.content.orEmpty().mapNotNull(::fileDiff)
        return TranscriptItem.ToolCall(
            key = "tool:${tool.toolCallId}",
            seq = seq,
            toolCallId = tool.toolCallId,
            title = tool.title,
            kind = tool.effectiveKind,
            status = tool.effectiveStatus,
            locations = tool.locations.orEmpty(),
            diffs = diffs,
            added = diffs.sumOf { it.addedLines },
            removed = diffs.sumOf { it.removedLines },
            content = tool.content.orEmpty(),
            rawInput = tool.rawInput,
            rawOutput = tool.rawOutput,
            meta = tool.meta,
            atMs = atMs,
        )
    }

    private fun placeholderTool(seq: Long, id: String, update: ToolCallUpdate, atMs: Long): TranscriptItem.ToolCall {
        val diffs = update.content.orEmpty().mapNotNull(::fileDiff)
        return TranscriptItem.ToolCall(
            key = "tool:$id",
            seq = seq,
            toolCallId = id,
            title = update.title ?: update.kind?.value.orEmpty(),
            kind = update.kind ?: ToolKind.Other,
            status = update.status ?: ToolCallStatus.Pending,
            locations = update.locations.orEmpty(),
            diffs = diffs,
            added = diffs.sumOf { it.addedLines },
            removed = diffs.sumOf { it.removedLines },
            content = update.content.orEmpty(),
            rawInput = update.rawInput,
            rawOutput = update.rawOutput,
            meta = update.meta,
            atMs = atMs,
        )
    }

    private fun mergeTool(card: TranscriptItem.ToolCall, update: ToolCallUpdate, atMs: Long): TranscriptItem.ToolCall {
        val content = update.content
        val diffs = content?.mapNotNull(::fileDiff)
        val status = update.status ?: card.status
        return card.copy(
            title = update.title ?: card.title,
            kind = update.kind ?: card.kind,
            status = status,
            endedAtMs = settledAt(card, status, atMs),
            locations = update.locations ?: card.locations,
            diffs = diffs ?: card.diffs,
            added = diffs?.sumOf { it.addedLines } ?: card.added,
            removed = diffs?.sumOf { it.removedLines } ?: card.removed,
            content = content ?: card.content,
            rawInput = update.rawInput ?: card.rawInput,
            rawOutput = update.rawOutput ?: card.rawOutput,
            meta = mergeMeta(card.meta, update.meta),
        )
    }

    /** An update's `_meta` keys win; keys it leaves out (Claude's tool name, its parent) stay. */
    private fun mergeMeta(current: JsonElement?, update: JsonElement?): JsonElement? = when {
        update == null -> current
        current is JsonObject && update is JsonObject -> JsonObject(current + update)
        else -> update
    }

    private fun upsertTool(items: MutableList<TranscriptItem>, tool: TranscriptItem.ToolCall, atMs: Long) {
        val index = items.indexOfFirst { it is TranscriptItem.ToolCall && it.toolCallId == tool.toolCallId }
        if (index >= 0) {
            val current = items[index] as TranscriptItem.ToolCall
            items[index] = tool.copy(
                seq = current.seq,
                subagentText = current.subagentText ?: tool.subagentText,
                atMs = current.atMs,
                endedAtMs = settledAt(current, tool.status, atMs),
            )
        } else {
            items.add(tool)
        }
    }

    /**
     * The settle stamp after an update: kept once set, else [atMs] when a live update moves a
     * stamped, running card to completed or failed.
     */
    private fun settledAt(card: TranscriptItem.ToolCall, status: ToolCallStatus, atMs: Long): Long? = when {
        card.endedAtMs != null -> card.endedAtMs
        atMs > 0 && card.atMs > 0 && card.status in RUNNING && status in SETTLED -> atMs
        else -> null
    }

    private val RUNNING = setOf(ToolCallStatus.Pending, ToolCallStatus.InProgress)
    private val SETTLED = setOf(ToolCallStatus.Completed, ToolCallStatus.Failed)

    private fun fileDiff(content: ToolCallContent): FileDiff? = when (content) {
        is ToolCallContent.Diff -> FileDiff(content.path, content.oldText, content.newText)
        else -> null
    }

    private fun applyInfo(model: TranscriptModel, event: SessionEvent.SessionInfoUpdated): TranscriptModel {
        var next = model
        when (val title = event.title) {
            TitleChange.Unchanged -> Unit
            TitleChange.Cleared -> next = next.copy(title = null)
            is TitleChange.Set -> next = next.copy(title = title.title)
        }
        val notices = next.notices.toMutableList()
        val compaction = event.compaction
        if (compaction != null) {
            val text = when (compaction.status) {
                "started" -> "Compacting context"
                "failed" -> "Compaction failed"
                else -> null
            }
            notices.removeAll { it.kind == NoticeKind.Compaction }
            if (text != null) notices.add(Notice(NoticeKind.Compaction, text))
        }
        val retry = event.retry
        if (retry != null) {
            notices.removeAll { it.kind == NoticeKind.Retry }
            if (retry != JsonNull) {
                val attempt = (retry as? JsonObject)?.get("attempt") as? JsonPrimitive
                val number = attempt?.longOrNull ?: attempt?.intOrNull?.toLong()
                notices.add(Notice(NoticeKind.Retry, "Retrying, attempt ${number ?: 1}"))
            }
        }
        return next.copy(notices = notices).recompute()
    }

    /**
     * What the host's `chat_activity` says of this chat: [works], or null while it has not said. While it works, its last
     * turn is open, whoever saw it start. Idle ends work outside a turn; an open turn ends by its own event. Only a turn
     * that was open before the host first spoke goes too: a history page calls the turn of a host that crashed open.
     */
    fun hostActivity(model: TranscriptModel, works: Boolean?): TranscriptModel {
        if (model.hostWorks == works || model.gone) return model
        val idle = works == false
        return model.copy(
            hostWorks = works,
            agentWorking = model.agentWorking && !idle,
            openTurn = model.openTurn.takeUnless { idle && model.hostWorks == null },
        ).recompute()
    }

    /**
     * The run state after a fold: an open turn, a working agent or a host that says so is running, waiting cards,
     * questions and elicitations ask for input, and a remembered error with nothing running is a failed turn.
     */
    private fun TranscriptModel.recompute(): TranscriptModel {
        val state = when {
            openTurn != null || agentWorking || hostWorks == true -> RunState.Running
            waitsForAnswer -> RunState.NeedsInput
            lastError != null -> RunState.Failed
            else -> RunState.Idle
        }
        return if (state == runState) this else copy(runState = state)
    }

    /** The visible text of a block list: text blocks joined, no reasoning, no images. */
    private fun List<ContentBlock>.wordsOnly(): String = filterIsInstance<ContentBlock.Text>().joinToString("\n") { it.text }

    private fun List<ContentBlock>.blockText(): String = mapNotNull { block ->
        when (block) {
            is ContentBlock.Text -> block.text
            is ContentBlock.ResourceLink -> block.title ?: block.name
            else -> null
        }
    }.joinToString("\n")
}

/**
 * Whether a tail that was asked for [limit] messages is the whole log. The host sends fewer when it read the log from
 * its start. It can also send fewer after a crash inside a turn, which leaves its count of the messages too low, and
 * then the page mostly starts in the middle of that turn and not with the user.
 */
internal fun MaterializedSessionPayload.isWholeLog(limit: Int): Boolean =
    messages.size < limit && (messages.isEmpty() || messages.first().role == ChunkRole.User)
