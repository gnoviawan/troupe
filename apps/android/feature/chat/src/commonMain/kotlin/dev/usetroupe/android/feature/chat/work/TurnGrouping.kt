package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallStatus

/*
 * The transcript's turn grouping, ported function by function from
 * `components/chat/chat-timeline.ts` (web is the source of truth; line numbers cite it).
 */

private class Stamped(val item: TimelineItem, val seq: Long?, val ts: Long, val order: Int)

/**
 * Merge messages, tool calls and agent-switch markers into one timeline in arrival order
 * (`buildTimeline`, `chat-timeline.ts:70-131`). Ordering key: `seq`; seqless history sorts first,
 * by timestamp; source order breaks ties. Restored summaries, plan writes, a subagent's own calls
 * and a `subagent_start` whose dispatch card exists never become rows.
 */
fun buildTimeline(
    messages: List<WorkMessage>,
    toolCalls: List<WorkToolCall>,
    switches: List<AgentSwitch> = emptyList(),
): List<TimelineItem> {
    val stamped = ArrayList<Stamped>(messages.size + toolCalls.size + switches.size)
    messages.forEachIndexed { i, message ->
        stamped += Stamped(TimelineItem.Message(message.id, message), message.seq, message.timestamp, i)
    }
    val callIds = toolCalls.mapTo(HashSet()) { it.toolCallId }
    toolCalls.forEachIndexed { i, tool ->
        if (tool.restoredSummary) return@forEachIndexed
        if (tool.planTool) return@forEachIndexed
        if (tool.parentToolCallId != null && tool.parentToolCallId in callIds) return@forEachIndexed
        if (tool.startedDispatchId != null && tool.startedDispatchId in callIds) return@forEachIndexed
        stamped += Stamped(TimelineItem.Tool(tool.toolCallId, tool), tool.seq, tool.timestamp ?: 0L, 1000 + i)
    }
    switches.forEachIndexed { i, record ->
        stamped += Stamped(TimelineItem.Switch(record.id, record), record.seq, record.timestamp, 2000 + i)
    }
    val sorted = stamped.sortedWith(
        Comparator { a, b ->
            val aHas = a.seq != null
            val bHas = b.seq != null
            when {
                aHas != bHas -> if (aHas) 1 else -1
                aHas -> a.seq!!.compareTo(b.seq!!)
                a.ts != b.ts -> a.ts.compareTo(b.ts)
                else -> a.order.compareTo(b.order)
            }
        },
    )
    return sorted.map { it.item }
}

/**
 * Merge adjacent thought messages into one group keyed by its first message id, so a new chunk
 * never remounts the group (`consolidateThoughtGroups`, `chat-timeline.ts:137-165`).
 */
fun consolidateThoughtGroups(items: List<TimelineItem>): List<TimelineItem> {
    val out = ArrayList<TimelineItem>(items.size)
    var batch = ArrayList<WorkMessage>()
    fun flush() {
        if (batch.isEmpty()) return
        out += TimelineItem.ThoughtGroup(batch[0].id, batch)
        batch = ArrayList()
    }
    for (item in items) {
        if (item is TimelineItem.Message && item.message.role == MessageRole.Thought) {
            batch += item.message
        } else {
            flush()
            out += item
        }
    }
    flush()
    return out
}

private val PLAN_FENCE = Regex("(?:^|\\n)```termul-plan\\r?\\n[\\s\\S]*?\\r?\\n```\\n?")

/** Drop persisted `termul-plan` fences from text about to render (`lib/plan-session.ts:385-388`). */
fun stripTermulPlanFences(text: String): String {
    if (!text.contains("termul-plan")) return text
    return PLAN_FENCE.replace(text) { if (it.value.startsWith("\n")) "\n" else "" }
}

/** A message's joined text blocks, plan fences removed (`agentText`, `chat-timeline.ts:184-195`). */
fun agentText(message: WorkMessage): String =
    stripTermulPlanFences(message.blocks.filterIsInstance<MessageBlock.Text>().joinToString("") { it.text })

/** Any text block with visible text once plan fences go (`hasSubstantiveText`, `:200-209`). */
fun hasSubstantiveText(message: WorkMessage): Boolean =
    message.blocks.any { it is MessageBlock.Text && stripTermulPlanFences(it.text).isNotBlank() }

private fun joinedTurnText(agentMessages: List<WorkMessage>): String =
    agentMessages.map(::agentText).filter { it.isNotEmpty() }.joinToString("\n\n")

private fun hasMediaContent(message: WorkMessage): Boolean = message.blocks.any { it !is MessageBlock.Text }

private fun itemTimestamp(item: TimelineItem?): Long? = when (item) {
    null -> null
    is TimelineItem.Tool -> item.tool.timestamp?.takeIf { it > 0 }
    is TimelineItem.ThoughtGroup -> item.messages.map { it.timestamp }.filter { it > 0 }.maxOrNull()
    is TimelineItem.Switch -> item.switch.timestamp.takeIf { it > 0 }
    is TimelineItem.Message -> item.message.timestamp.takeIf { it > 0 }
    is TimelineItem.Worktree, is TimelineItem.Reload -> null
}

/** A subagent dispatch: the host attached its record (`isSubagentCall`). */
val WorkToolCall.isSubagentCall: Boolean get() = subagent != null

/** True while the call has not settled (`isToolCallRunning`). */
val WorkToolCall.isRunning: Boolean
    get() = status == ToolCallStatus.Pending || status == ToolCallStatus.InProgress

/**
 * A failed or unfinished tool call flags the turn; subagents are left out
 * (`activityNeedsAttention`, `chat-timeline.ts:320-329`).
 */
fun activityNeedsAttention(items: List<TimelineItem>): Boolean = items.any { item ->
    item is TimelineItem.Tool &&
        !item.tool.isSubagentCall &&
        (item.tool.status == ToolCallStatus.Failed || item.tool.isRunning)
}

/**
 * Partition user-to-user turns into one activity disclosure plus the visible reply messages
 * (`groupTurnActivity`, `chat-timeline.ts:339-466`). While a turn is live every agent message sits
 * inside the activity (only media-bearing messages stay outside); when it ends, the last agent
 * message with real text moves out as the final reply.
 */
fun groupTurnActivity(items: List<TimelineItem>, activeTurn: Boolean): List<TurnTimelineItem> {
    val out = ArrayList<TurnTimelineItem>()
    var user: TimelineItem? = null
    var turn = ArrayList<TimelineItem>()
    var turnIndex = 0

    fun flush(active: Boolean) {
        if (user == null && turn.isEmpty() && !active) return

        var finalTextIndex = -1
        if (!active) {
            for (i in turn.indices.reversed()) {
                val item = turn[i]
                if (item !is TimelineItem.Message || item.message.role != MessageRole.Agent) break
                if (hasSubstantiveText(item.message)) {
                    finalTextIndex = i
                    break
                }
                // Empty text-only tails and attachment-only replies stay visible on their own and
                // don't disqualify the text before them.
            }
        }

        val visibleResponseIndices = HashSet<Int>()
        turn.forEachIndexed { index, item ->
            if (item !is TimelineItem.Message || item.message.role != MessageRole.Agent) return@forEachIndexed
            if (hasMediaContent(item.message)) visibleResponseIndices += index
        }
        if (finalTextIndex >= 0) visibleResponseIndices += finalTextIndex

        val visibleResponses = turn.filterIndexed { index, item ->
            index in visibleResponseIndices && item is TimelineItem.Message
        }.map { it as TimelineItem.Message }
        val activityItems = turn.filterIndexed { index, item ->
            if (index in visibleResponseIndices) return@filterIndexed false
            // Keep only the trailing empty streaming tail (its caret renders there); drop other
            // empty agent messages so they leave no blank bubble.
            !(
                item is TimelineItem.Message &&
                    item.message.role == MessageRole.Agent &&
                    !hasSubstantiveText(item.message) &&
                    !hasMediaContent(item.message) &&
                    !(index == turn.size - 1 && item.message.streaming)
                )
        }
        val allAgentText = joinedTurnText(
            turn.mapNotNull { item ->
                (item as? TimelineItem.Message)?.message?.takeIf { it.role == MessageRole.Agent }
            },
        )

        val currentUser = user
        if (currentUser != null) out += currentUser

        if (activityItems.isNotEmpty() || active) {
            val startedAt = (currentUser as? TimelineItem.Message)?.message?.timestamp?.takeIf { it > 0 }
            val endedAt = turn.mapNotNull(::itemTimestamp).maxOrNull()
            val durationMs = if (!active && startedAt != null && endedAt != null && endedAt > startedAt) {
                endedAt - startedAt
            } else {
                null
            }
            out += TurnActivityItem(
                key = "activity:${currentUser?.key ?: turn.firstOrNull()?.key ?: turnIndex}",
                items = activityItems,
                active = active,
                durationMs = durationMs,
                attentionRequired = activityNeedsAttention(activityItems),
                hasFinalResponse = visibleResponses.isNotEmpty(),
                // A running turn whose prompt is above the loaded page began before anything known here.
                startedAt = startedAt ?: activityItems.firstNotNullOfOrNull(::itemTimestamp).takeUnless { active && currentUser == null },
            )
        }

        // The turn tail carries the turn-level copy: prefer the last visible reply with text.
        var turnTailIndex = visibleResponses.size - 1
        for (i in visibleResponses.indices.reversed()) {
            if (hasSubstantiveText(visibleResponses[i].message)) {
                turnTailIndex = i
                break
            }
        }
        visibleResponses.forEachIndexed { index, response ->
            val isTurnTail = index == turnTailIndex
            out += response.copy(
                isTurnTail = isTurnTail,
                turnText = if (isTurnTail && allAgentText.isNotEmpty()) allAgentText else null,
            )
        }

        user = null
        turn = ArrayList()
        turnIndex += 1
    }

    for (i in items.indices) {
        val item = items[i]
        if (item is TimelineItem.Message && item.message.role == MessageRole.User) {
            if (user != null || turn.isNotEmpty()) flush(false)
            user = item
        } else if (item is TimelineItem.Switch || item is TimelineItem.Worktree || item is TimelineItem.Reload) {
            // Top-level rows: they close the open turn and never land inside it.
            flush(false)
            out += item
        } else {
            turn += item
        }
        if (i == items.size - 1) flush(activeTurn)
    }
    if (items.isEmpty() && activeTurn) flush(true)
    return out
}

/**
 * Where a turn's activity stands: `Active` while its turn runs, `Ended` for the latest turn, else
 * `Superseded` (`activityParentTurn`, `chat-timeline.ts`). A steered message splits its turn's
 * activity, and each part stands where the turn's last part does.
 */
fun activityParentTurn(items: List<TurnTimelineItem>, group: TurnActivityItem): ParentTurn {
    if (group.active) return ParentTurn.Active
    var turnActive: Boolean? = null
    for (item in items.asReversed()) {
        when (item) {
            is TurnActivityItem -> {
                if (item.key == group.key) return if (turnActive == true) ParentTurn.Active else ParentTurn.Ended
                turnActive = turnActive ?: item.active
            }
            is TimelineItem.Message -> if (item.message.role == MessageRole.User && !item.message.steered) return ParentTurn.Superseded
            is TimelineItem.Switch, is TimelineItem.Worktree, is TimelineItem.Reload -> return ParentTurn.Superseded
            else -> Unit
        }
    }
    return ParentTurn.Superseded
}

/** What the agent said, in its order, in a finished turn without an answer. [key] is the turn's last activity. */
data class UnansweredTurn(val key: String, val messages: List<WorkMessage>) {
    val text: String get() = joinedTurnText(messages)
}

/**
 * The newest finished turn that has words of the agent, when those words are not an answer: a step came after
 * them. Null when the newest words are an answer. A running turn does not count, nor does one without a word.
 */
fun latestUnansweredTurn(items: List<TurnTimelineItem>): UnansweredTurn? {
    var key: String? = null
    var running = false
    val said = ArrayList<WorkMessage>()
    fun turn(): UnansweredTurn? = key?.takeIf { !running && said.isNotEmpty() }?.let { UnansweredTurn(it, said.asReversed().toList()) }
    for (item in items.asReversed()) {
        when {
            item is TurnActivityItem -> {
                running = running || item.active
                key = key ?: item.key
                said += item.items.asReversed().mapNotNull { step ->
                    (step as? TimelineItem.Message)?.message?.takeIf { it.role == MessageRole.Agent && hasSubstantiveText(it) }
                }
            }
            item is TimelineItem.Message && item.message.role == MessageRole.Agent -> {
                if (running || said.isEmpty()) return null
                said += item.message
            }
            item is TimelineItem.Message && item.message.steered -> Unit
            item is TimelineItem.Message || item is TimelineItem.Switch || item is TimelineItem.Worktree || item is TimelineItem.Reload -> {
                turn()?.let { return it }
                key = null
                running = false
                said.clear()
            }
        }
    }
    return turn()
}

/**
 * Whether a subagent still runs (`isSubagentRunning`, `tool-call-summary.ts:255-266`): only a
 * running record of a chat whose agent process is live can; a live-progress source holds it across
 * turns; a background launch runs until a newer user turn; a foreground one while its turn runs.
 */
fun isSubagentRunning(call: WorkToolCall, parentTurn: ParentTurn, agentLive: Boolean): Boolean {
    val record = call.subagent ?: return false
    if (!agentLive) return false
    if (record.activity == SubagentActivity.Idle || record.activity == SubagentActivity.Unknown) return false
    if (record.liveProgress) return true
    if (record.background && call.status == ToolCallStatus.Completed) return parentTurn != ParentTurn.Superseded
    return parentTurn == ParentTurn.Active
}

/** A subagent's row status (`subagentStatus`, `subagent-strip.ts:144-161`). */
fun subagentStatus(call: WorkToolCall, parentTurn: ParentTurn, agentLive: Boolean): SubagentStatus {
    if (isSubagentRunning(call, parentTurn, agentLive)) return SubagentStatus.Running
    val record = call.subagent ?: return SubagentStatus.Stopped
    return when (record.activity) {
        SubagentActivity.Idle -> when (record.endReason) {
            SubagentEndReason.Completed -> SubagentStatus.Done
            SubagentEndReason.Failed -> SubagentStatus.Failed
            SubagentEndReason.Cancelled, SubagentEndReason.Unexplained -> SubagentStatus.Stopped
        }
        SubagentActivity.Unknown -> SubagentStatus.Stopped
        SubagentActivity.Running, SubagentActivity.RequiresAction ->
            if (record.background && agentLive) SubagentStatus.Done else SubagentStatus.Stopped
    }
}

/** A running subagent that waits on the user reads "Needs input" (`isSubagentWaiting`). */
fun isSubagentWaiting(call: WorkToolCall, status: SubagentStatus): Boolean =
    status == SubagentStatus.Running && call.subagent?.activity == SubagentActivity.RequiresAction

/**
 * A subagent row's duration from the host start stamp (the call's arrival when absent): live
 * elapsed while running, else the agent's own total, the host end stamp or the observed settle
 * time, in that order (`subagentDurationMs`, `subagent-strip.ts:178-191`).
 */
fun subagentDurationMs(call: WorkToolCall, status: SubagentStatus, now: Long, observedSettledAt: Long? = null): Long? {
    val record = call.subagent
    val started = record?.startedAt ?: call.timestamp
    if (status == SubagentStatus.Running) return started?.let { now - it }
    val total = record?.usageDurationMs
    if (total != null && record?.background != true) return total
    if (started == null) return total
    val endedAt = record?.endedAt ?: observedSettledAt
    return if (endedAt != null) maxOf(0L, endedAt - started) else total
}

/** Earliest start to latest end over a group's members (`SubagentSpanElapsed`, `subagent-time.tsx:81-102`). */
fun subagentSpanMs(members: List<Pair<WorkToolCall, SubagentStatus>>, now: Long): Long? {
    var start: Long? = null
    var end: Long? = null
    for ((call, status) in members) {
        val started = call.subagent?.startedAt ?: call.timestamp ?: continue
        val duration = subagentDurationMs(call, status, now) ?: continue
        start = if (start == null) started else minOf(start, started)
        end = if (end == null) started + duration else maxOf(end, started + duration)
    }
    return if (start != null && end != null) end - start else null
}
