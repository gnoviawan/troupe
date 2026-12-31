package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.HeldBackgroundCommands
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.spliced
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.GitStatusEntry
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.PlanEntry
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.work.AgentSwitch
import dev.usetroupe.android.feature.chat.work.BackgroundRow
import dev.usetroupe.android.feature.chat.work.ChangedFile
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.chat.work.ChangesSource
import dev.usetroupe.android.feature.chat.work.ChangesUiState
import dev.usetroupe.android.feature.chat.work.ChatWorkUiState
import dev.usetroupe.android.feature.chat.work.LineStat
import dev.usetroupe.android.feature.chat.work.MessageBlock
import dev.usetroupe.android.feature.chat.work.MessageRole
import dev.usetroupe.android.feature.chat.work.ParentTurn
import dev.usetroupe.android.feature.chat.work.PlanItem
import dev.usetroupe.android.feature.chat.work.PlanPriority
import dev.usetroupe.android.feature.chat.work.PlanStatus
import dev.usetroupe.android.feature.chat.work.StripStatus
import dev.usetroupe.android.feature.chat.work.SubagentActivity
import dev.usetroupe.android.feature.chat.work.SubagentEndReason
import dev.usetroupe.android.feature.chat.work.SubagentInfo
import dev.usetroupe.android.feature.chat.work.SubagentRowState
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.TimelineItem
import dev.usetroupe.android.feature.chat.work.TurnActivityItem
import dev.usetroupe.android.feature.chat.work.TurnTimelineItem
import dev.usetroupe.android.feature.chat.work.WorkMessage
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.feature.chat.work.WorkTranscriptItem
import dev.usetroupe.android.feature.chat.work.activityParentTurn
import dev.usetroupe.android.feature.chat.work.agentText
import dev.usetroupe.android.feature.chat.work.buildTimeline
import dev.usetroupe.android.feature.chat.work.commandOutput
import dev.usetroupe.android.feature.chat.work.commandWord
import dev.usetroupe.android.feature.chat.work.consolidateThoughtGroups
import dev.usetroupe.android.feature.chat.work.describeToolCall
import dev.usetroupe.android.feature.chat.work.failedStripText
import dev.usetroupe.android.feature.chat.work.groupTurnActivity
import dev.usetroupe.android.feature.chat.work.isFileCreation
import dev.usetroupe.android.feature.chat.work.isRunning
import dev.usetroupe.android.feature.chat.work.isSubagentCall
import dev.usetroupe.android.feature.chat.work.lastFailedStep
import dev.usetroupe.android.feature.chat.work.latestUnansweredTurn
import dev.usetroupe.android.feature.chat.work.readableOutput
import dev.usetroupe.android.feature.chat.work.replyUnder
import dev.usetroupe.android.feature.chat.work.subagentRowState
import dev.usetroupe.android.feature.chat.work.subagentStatus
import dev.usetroupe.android.feature.chat.work.toolCallChangedPaths
import dev.usetroupe.android.feature.chat.work.toolCallPath
import dev.usetroupe.android.feature.chat.work.troupeToolName
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull

/** One chat's work, projected once per transcript: its tool calls and the grouped timeline. */
data class WorkProjection(val calls: List<WorkToolCall>, val timeline: List<TurnTimelineItem>)

/**
 * Pure projections of W2's [TranscriptModel] onto F3b's work models: the transcript's work rows
 * (turn activity, tool cards, thoughts, subagent dispatches), the plan bar, and the status rail
 * (subagents of the current turn and the files the chat changed).
 *
 * The web client is the source (`chat-timeline.ts`, `use-current-turn-subagents.ts`,
 * `use-chat-changed-files.ts`, `plan-session.ts`, `tool-call-results.ts`); Rune's ingest
 * (`apps/rune/crates/model/src/acp/subagent.rs`) is the reference for the `_meta` records.
 */
object WorkMapping {
    /** The host's subagent record on a dispatch card. */
    const val SUBAGENT_META = "termul/subagent"

    /** A call that steers existing subagents. */
    const val SUBAGENT_CONTROL_META = "termul/subagentControl"

    /** The host's sub-agent card id for an orchestrated run (`subagentDispatchId`). */
    const val DISPATCH_PREFIX = "termul-subagent:"

    /** Key prefix W2 gives subagent text that arrived before its dispatch card. */
    private const val ORPHAN_SUBAGENT_TEXT = "sub:"

    /** Rune's `MAX_PARENT_ID_CHARS`: a longer parent id is not a tool use id. */
    private const val MAX_PARENT_ID_CHARS = 256

    /** How far into an agent's result envelope the tool's own JSON may sit (`RESULT_DEPTH`). */
    private const val RESULT_DEPTH = 4

    /** Deeper JSON text is not parsed (`PRETTY_JSON_MAX_DEPTH`). */
    private const val MAX_JSON_NESTING = 64

    private val ENVELOPE_KEYS = listOf("structuredContent", "content", "Ok", "result", "output", "text")

    private val PLAN_TOOL_NAMES = setOf("plan", "todowrite", "todo_write", "update_plan", "updatetodos", "update_todos")

    /** The turn still runs: its activity stays open and every reply stays inside it. */
    fun activeTurn(model: TranscriptModel): Boolean = model.busy || model.runState == RunState.NeedsInput

    /** Something on screen counts time: the live turn or a subagent whose record says it runs. */
    fun needsClock(model: TranscriptModel): Boolean = activeTurn(model) || model.items.any { item ->
        item is TranscriptItem.ToolCall && subagentRecord(item.meta)?.string("activity").let { it == "running" || it == "requires_action" }
    }

    fun project(model: TranscriptModel): WorkProjection {
        val calls = toolCalls(model)
        val timeline = groupTurnActivity(consolidateThoughtGroups(buildTimeline(messages(model), calls, switches(model))), activeTurn(model))
        return WorkProjection(calls, timeline)
    }

    // ---- transcript rows -----------------------------------------------------------------------

    /**
     * The transcript, one row per grouped timeline item: user messages and visible replies are
     * F3a rows; a turn's activity (its tool calls, thoughts, narration and subagents) is one
     * agent-work row. Plans draw in the plan bar, permission cards in the composer, and agent
     * errors in the composer's turn-error band, so none of them is a row. An agent switch is a
     * divider named by [agentName] (a stored config id to its name), and a summary-only handoff
     * prompt draws nothing: the divider already carries the summary.
     */
    fun rows(
        model: TranscriptModel,
        projection: WorkProjection = project(model),
        agentName: (String) -> String? = { null },
    ): List<TranscriptRow> {
        val timeline = projection.timeline
        val users = model.items.filterIsInstance<TranscriptItem.UserMessage>().associateBy { it.key }
        val markers = model.switches.associateBy { it.key }
        val replies = model.items.filterIsInstance<TranscriptItem.AssistantText>().associateBy { it.key }
        val unanswered = latestUnansweredTurn(timeline)
        val lastReplyKey = if (unanswered != null) null else timeline.lastOrNull { it is TimelineItem.Message && it.message.role == MessageRole.Agent }?.key
        val statusLine = model.statusLine
        val waiting = model.waitsForAnswer
        val lastUser = timeline.indexOfLast { it is TimelineItem.Message && it.message.role == MessageRole.User }
        val stoppedKey = if (model.stopped) timeline.drop(lastUser + 1).lastOrNull { it is TurnActivityItem }?.key else null
        return timeline.mapNotNull { item ->
            when (item) {
                is TimelineItem.Message -> when (item.message.role) {
                    MessageRole.User -> {
                        val user = users[item.key]
                        if (user?.handoffBoundary == true) return@mapNotNull null
                        TranscriptRow.User(
                            key = item.key,
                            messageId = user?.turnId?.value ?: item.key,
                            text = user?.text ?: agentText(item.message),
                            attachments = user?.attachments.orEmpty(),
                        )
                    }
                    MessageRole.Agent -> {
                        val markdown = agentText(item.message)
                        TranscriptRow.Assistant(
                            key = item.key,
                            messageId = replies[item.key]?.messageId ?: item.key,
                            markdown = markdown,
                            streaming = item.message.streaming && item.key == lastReplyKey,
                            turnTail = item.isTurnTail,
                            lastReply = item.key == lastReplyKey,
                            retryOffered = false,
                            turnText = item.turnText ?: markdown,
                            cardId = item.message.cardId,
                            attachments = replies[item.key]?.attachments.orEmpty(),
                        )
                    }
                    MessageRole.Thought -> null
                }
                is TurnActivityItem -> TranscriptRow.AgentWork(
                    key = item.key,
                    work = WorkTranscriptItem(
                        item,
                        activityParentTurn(timeline, item),
                        statusLine.takeIf { item.active },
                        stopped = item.key == stoppedKey,
                        waiting = item.active && waiting,
                    ),
                    reply = unanswered?.replyUnder(item),
                )
                is TimelineItem.Tool, is TimelineItem.ThoughtGroup ->
                    TranscriptRow.AgentWork(item.key, WorkTranscriptItem(item, ParentTurn.Ended))
                is TimelineItem.Switch -> markers[item.key]?.let { marker ->
                    TranscriptRow.AgentSwitch(
                        key = item.key,
                        fromName = agentName(marker.fromConfigId),
                        toName = agentName(marker.toConfigId),
                        summary = marker.summaryText.ifBlank { null },
                    )
                }
                else -> null
            }
        }
    }

    /**
     * Messages in log order. Subagent text that arrived before its dispatch card is dropped, as
     * Rune drops an orphan chunk: it is the subagent's, never the main reply.
     */
    fun messages(model: TranscriptModel): List<WorkMessage> {
        // Text that arrived last keeps its streaming mark; with nothing at work it is finished.
        val busy = model.busy
        return model.items.mapNotNull { item ->
            when (item) {
                is TranscriptItem.UserMessage ->
                    WorkMessage(item.key, MessageRole.User, userBlocks(item), timestamp = item.atMs, seq = item.seq, steered = item.steered)
                is TranscriptItem.AssistantText -> if (item.key.startsWith(ORPHAN_SUBAGENT_TEXT)) {
                    null
                } else {
                    WorkMessage(
                        item.key,
                        MessageRole.Agent,
                        listOf(MessageBlock.Text(item.text)) + item.media.map(::messageBlock),
                        timestamp = item.atMs,
                        seq = item.seq,
                        streaming = item.streaming && busy,
                    )
                }
                is TranscriptItem.Thought ->
                    WorkMessage.text(item.key, MessageRole.Thought, item.text, timestamp = item.atMs, seq = item.seq, streaming = item.streaming && busy)
                else -> null
            }
        }
    }

    /** The agent-switch markers, placed in the timeline by their seq. */
    fun switches(model: TranscriptModel): List<AgentSwitch> = model.switches.map { AgentSwitch(it.key, it.atMs, it.seq) }

    private fun userBlocks(item: TranscriptItem.UserMessage): List<MessageBlock> {
        val blocks = item.blocks.map(::messageBlock)
        return blocks.ifEmpty { listOf(MessageBlock.Text(item.text)) }
    }

    private fun messageBlock(block: ContentBlock): MessageBlock = when (block) {
        is ContentBlock.Text -> MessageBlock.Text(block.text)
        is ContentBlock.Image -> MessageBlock.Media("image")
        is ContentBlock.Audio -> MessageBlock.Media("audio")
        is ContentBlock.ResourceLink -> MessageBlock.Media("resource_link")
        is ContentBlock.Resource -> MessageBlock.Media("resource")
        is ContentBlock.Unknown -> MessageBlock.Media("unknown")
    }

    // ---- tool calls ----------------------------------------------------------------------------

    /** Every tool card as F3b's [WorkToolCall], with the subagent records and their child calls resolved. */
    fun toolCalls(model: TranscriptModel): List<WorkToolCall> = toolCalls(model.items.filterIsInstance<TranscriptItem.ToolCall>())

    /**
     * Only the calls [subagents] looks at, and what those subagents called. The restart and switch
     * checks need no more, and they read it on the main thread: on a tap, and with every new model
     * while the restart question is open. Hold it per model ([ModelMemo]).
     */
    fun subagentCalls(model: TranscriptModel): List<WorkToolCall> = toolCalls(
        model.items.filterIsInstance<TranscriptItem.ToolCall>().filter { subagentRecord(it.meta) != null || parentToolUseId(it.meta as? JsonObject) != null },
    )

    private fun toolCalls(items: List<TranscriptItem.ToolCall>): List<WorkToolCall> {
        val base = items.map(::baseToolCall)
        val children = base.filter { it.parentToolCallId != null }.groupBy { it.parentToolCallId }
        return items.zip(base) { item, call ->
            val record = subagentRecord(item.meta) ?: return@zip call
            call.copy(subagent = subagentInfo(record, call, item.subagentText, children[call.toolCallId].orEmpty()))
        }
    }

    private fun baseToolCall(item: TranscriptItem.ToolCall): WorkToolCall {
        val content = item.content.ifEmpty { item.diffs.map { ToolCallContent.Diff(it.path, it.oldText, it.newText) } }
        val meta = item.meta as? JsonObject
        val restoredStat = content.none { it is ToolCallContent.Diff } && (item.added > 0 || item.removed > 0)
        val call = WorkToolCall(
            toolCallId = item.toolCallId,
            title = item.title.ifBlank { null },
            kind = item.kind,
            status = item.status,
            content = content,
            locations = item.locations,
            rawInput = item.rawInput,
            rawOutput = item.rawOutput,
            meta = item.meta,
            timestamp = item.atMs.takeIf { it > 0 },
            seq = item.seq,
            subagentControl = meta?.get(SUBAGENT_CONTROL_META) is JsonObject,
            diffStat = if (restoredStat) LineStat(item.added.toInt(), item.removed.toInt()) else null,
            parentToolCallId = parentToolUseId(meta)?.takeIf { it != item.toolCallId },
            restoredSummary = item.restored,
            observedEndedAt = item.endedAtMs,
        )
        val answer = askUserAnswer(call)
        return call.copy(
            planTool = isPlanToolCall(call),
            startedDispatchId = subagentStartRunId(call)?.let { DISPATCH_PREFIX + it },
            answerLine = answer?.line,
            answerCancelled = answer?.cancelled == true,
        )
    }

    /** Claude's `_meta.claudeCode.parentToolUseId`: the dispatch a subagent's own call belongs to. */
    private fun parentToolUseId(meta: JsonObject?): String? =
        (meta?.get("claudeCode") as? JsonObject)?.string("parentToolUseId")?.takeIf { it.length <= MAX_PARENT_ID_CHARS }

    private fun subagentRecord(meta: JsonElement?): JsonObject? = (meta as? JsonObject)?.get(SUBAGENT_META) as? JsonObject

    /** The record's id, which `stop_subagent` names. */
    fun subagentId(meta: JsonElement?): String? = subagentRecord(meta)?.string("id")

    /**
     * The logo a subagent's avatar wears (`SubagentAvatar`, `SubagentGlyph`): an orchestrated run
     * names its own agent (`record.agent`: `configId`, else the live `agentId`), matched to the
     * catalog; a subagent the chat's agent runs natively wears [chatLogo]. Null draws the Bot.
     */
    fun subagentLogo(call: WorkToolCall, entries: List<ComposerAgentEntry>, chatLogo: AgentLogoSpec?): AgentLogoSpec? {
        val agent = subagentRecord(call.meta)?.get("agent") as? JsonObject ?: return chatLogo
        val keys = listOfNotNull(agent.string("configId"), agent.string("agentId"))
        val entry = keys.firstNotNullOfOrNull { key -> entries.firstOrNull { it.configId == key || it.id == key } }
        return entry?.let(ChatMapping::logo)
    }

    /** [subagentLogo] for every subagent dispatch in [calls], by tool call id. */
    fun subagentLogos(calls: List<WorkToolCall>, entries: List<ComposerAgentEntry>, chatLogo: AgentLogoSpec?): Map<String, AgentLogoSpec> =
        calls.mapNotNull { call ->
            if (call.subagent == null) return@mapNotNull null
            subagentLogo(call, entries, chatLogo)?.let { call.toolCallId to it }
        }.toMap()

    /**
     * The host's record (`_meta["termul/subagent"]`) as the rows read it, with the detail line
     * `subagentDetail` derives (`subagent-strip.ts:335-364`): while running, how many tools it used and
     * the newest child call or the newest line of text; once settled, the error or the first line of the result.
     */
    private fun subagentInfo(record: JsonObject, call: WorkToolCall, text: String?, children: List<WorkToolCall>): SubagentInfo {
        val activity = when (record.string("activity")) {
            "running" -> SubagentActivity.Running
            "requires_action" -> SubagentActivity.RequiresAction
            "idle" -> SubagentActivity.Idle
            else -> SubagentActivity.Unknown
        }
        val end = record["end"] as? JsonObject
        val endReason = when (end?.string("reason")) {
            "completed" -> SubagentEndReason.Completed
            "failed" -> SubagentEndReason.Failed
            "cancelled" -> SubagentEndReason.Cancelled
            else -> SubagentEndReason.Unexplained
        }
        val caps = record["caps"] as? JsonObject
        val agent = record["agent"] as? JsonObject
        val identity = agent?.string("name")?.let { name -> listOfNotNull(name, record.string("model")).joinToString(" · ") }
        val failed = activity == SubagentActivity.Idle && endReason == SubagentEndReason.Failed
        val result = readableOutput(call.rawOutput).ifBlank { null } ?: text
        val detail = when (activity) {
            SubagentActivity.Running, SubagentActivity.RequiresAction -> {
                val progress = children.lastOrNull()?.let(::subagentStep) ?: lastLine(text)
                val tools = children.size.takeIf { it > 0 }?.let { if (it == 1) "1 tool" else "$it tools" }
                // The count stands still while the step behind it changes.
                listOfNotNull(tools, progress?.ifEmpty { null }).joinToString(" · ").ifEmpty { null }
            }
            else -> if (failed) firstLine(end?.string("error")) ?: firstLine(result) else firstLine(result)
        }
        return SubagentInfo(
            title = record.string("title") ?: call.title ?: "Subagent",
            activity = activity,
            endReason = endReason,
            background = (record["background"] as? JsonPrimitive)?.booleanOrNull == true,
            liveProgress = (caps?.get("liveProgress") as? JsonPrimitive)?.booleanOrNull == true,
            canStop = caps?.string("stop") == "session-cancel" && record.string("id") != null,
            startedAt = record.long("startedAt"),
            endedAt = record.long("endedAt"),
            usageDurationMs = (record["usage"] as? JsonObject)?.long("durationMs"),
            agentName = identity,
            detail = detail,
            detailFailed = failed,
        )
    }

    /** A subagent's step in a few words: its file or search, never a command or a thought in full. A failed one is not "Built". */
    private fun subagentStep(call: WorkToolCall): String = when (call.kind?.value) {
        "execute" -> commandWord(describeToolCall(call).primary, running = call.status != ToolCallStatus.Completed)
        "think" -> stripWord(call)
        else -> describeToolCall(call).let { "${it.verb} ${it.primary}".trim() }
    }

    /** A plan or todo write (`isPlanToolCall`): the plan bar shows it instead of a card. */
    fun isPlanToolCall(call: WorkToolCall): Boolean {
        val input = call.rawInput as? JsonObject
        val claude = (call.meta as? JsonObject)?.get("claudeCode") as? JsonObject
        val names = listOfNotNull(call.title?.trim()?.ifEmpty { null }, claude?.string("toolName"), input?.string("_toolName"), input?.string("toolName"))
        return names.any { planToolLeaf(it) in PLAN_TOOL_NAMES }
    }

    /** `mcp__server__plan` and `server:plan` both become `plan` (`planToolLeaf`). */
    fun planToolLeaf(name: String): String =
        name.split('/', ':').last().split("__").last().trim().lowercase().replace('-', '_')

    /** The run a settled Troupe `subagent_start` call launched (`subagentStartRunId`). */
    fun subagentStartRunId(call: WorkToolCall): String? {
        if (call.status != ToolCallStatus.Completed) return null
        if (troupeToolName(call) != "subagent_start") return null
        return findResult(call) { obj -> obj.string("subagentId") }
    }

    /** An answered Troupe `ask_user`: the line the row keeps under its question. */
    data class AskUserAnswer(val line: String?, val cancelled: Boolean)

    /** `askUserAnswer` + `askUserAnswerLine` (`tool-call-results.ts`). */
    fun askUserAnswer(call: WorkToolCall): AskUserAnswer? {
        if (call.status != ToolCallStatus.Completed) return null
        if (troupeToolName(call) != "ask_user") return null
        return findResult(call) { obj ->
            val answers = obj["answers"] as? JsonArray
            val cancelled = (obj["cancelled"] as? JsonPrimitive)?.booleanOrNull
            if (answers == null && cancelled == null) return@findResult null
            if (cancelled == true) return@findResult AskUserAnswer("Dismissed", cancelled = true)
            val picked = answers.orEmpty().mapNotNull { (it as? JsonPrimitive)?.takeIf { p -> p.isString }?.content?.trim()?.ifEmpty { null } }
            val typed = obj.string("free_text")
            val parts = if (typed != null) picked + typed else picked
            AskUserAnswer(parts.joinToString(", ").ifEmpty { null }, cancelled = false)
        }
    }

    /** The tool's JSON result: its text content first, then its raw output (`findResult`). */
    private fun <T> findResult(call: WorkToolCall, accept: (JsonObject) -> T?): T? {
        for (item in call.content) {
            val block = (item as? ToolCallContent.Content)?.content as? ContentBlock.Text ?: continue
            parseObject(block.text)?.let(accept)?.let { return it }
        }
        return findIn(call.rawOutput, accept, RESULT_DEPTH)
    }

    private fun <T> findIn(value: JsonElement?, accept: (JsonObject) -> T?, depth: Int): T? {
        if (depth < 0 || value == null || value is JsonNull) return null
        return when (value) {
            is JsonPrimitive -> if (value.isString) parseObject(value.content)?.let(accept) else null
            is JsonArray -> value.firstNotNullOfOrNull { findIn(it, accept, depth - 1) }
            is JsonObject -> accept(value) ?: ENVELOPE_KEYS.firstNotNullOfOrNull { findIn(value[it], accept, depth - 1) }
        }
    }

    private fun parseObject(text: String): JsonObject? {
        val json = text.trim()
        if (!json.startsWith("{") || nestingExceeds(json)) return null
        return try {
            Json.parseToJsonElement(json) as? JsonObject
        } catch (_: Exception) {
            null
        }
    }

    private fun nestingExceeds(json: String): Boolean {
        var depth = 0
        var inString = false
        var escaped = false
        for (c in json) {
            if (inString) {
                when {
                    escaped -> escaped = false
                    c == '\\' -> escaped = true
                    c == '"' -> inString = false
                }
                continue
            }
            when (c) {
                '"' -> inString = true
                '{', '[' -> if (++depth > MAX_JSON_NESTING) return true
                '}', ']' -> depth--
            }
        }
        return false
    }

    // ---- plan ------------------------------------------------------------------------------

    /** The chat's plan (`plan_update`, newest wins); no plan draws no strip segment. */
    fun plan(model: TranscriptModel): List<PlanItem> {
        val plan = model.items.lastOrNull { it is TranscriptItem.Plan } as? TranscriptItem.Plan
        return plan?.entries.orEmpty().map(::planItem)
    }

    private fun planItem(entry: PlanEntry): PlanItem {
        val meta = entry.meta as? JsonObject
        return PlanItem(
            content = entry.content,
            status = when (entry.status.value) {
                "in_progress" -> PlanStatus.InProgress
                "completed" -> PlanStatus.Completed
                "cancelled" -> PlanStatus.Cancelled
                else -> PlanStatus.Pending
            },
            priority = when (entry.priority.value) {
                "high" -> PlanPriority.High
                "medium" -> PlanPriority.Medium
                else -> PlanPriority.Low
            },
            id = meta?.string("id"),
            detail = meta?.string("detail"),
        )
    }

    // ---- strip and sheet ---------------------------------------------------------------------------

    /**
     * The current turn's subagents in launch order, plus earlier ones that still run
     * (`useCurrentTurnSubagents` with `withRunningBackground`). [canControl] is a writable
     * connection with the chat's agent live: only then does a row offer Stop.
     */
    fun subagents(
        model: TranscriptModel,
        calls: List<WorkToolCall>,
        agentLive: Boolean,
        canControl: Boolean,
        nowMs: Long,
        stopping: Set<String> = emptySet(),
        logos: Map<String, AgentLogoSpec> = emptyMap(),
    ): List<SubagentRowState> {
        val active = activeTurn(model)
        val lastUserSeq = lastUserSeq(model)
        return calls.mapNotNull { call ->
            if (call.subagent == null || call.parentToolCallId != null) return@mapNotNull null
            val parent = parentTurn(call, active, lastUserSeq)
            val status = subagentStatus(call, parent, agentLive)
            if (parent == ParentTurn.Superseded && status != SubagentStatus.Running) return@mapNotNull null
            val row = subagentRowState(call, status, nowMs, logos[call.toolCallId])
            row.copy(canStop = row.canStop && canControl, stopping = call.toolCallId in stopping)
        }
    }

    /** The status [subagents] gives [call]'s subagent: the subagent screen reads the same one. */
    fun subagentStatusIn(model: TranscriptModel, call: WorkToolCall, agentLive: Boolean): SubagentStatus {
        return subagentStatus(call, parentTurn(call, activeTurn(model), lastUserSeq(model)), agentLive)
    }

    /** The prompt of the newest turn; a message steered into a turn starts none. */
    private fun lastUserSeq(model: TranscriptModel): Long? =
        model.items.lastOrNull { it is TranscriptItem.UserMessage && !it.spliced && !it.steered }?.seq

    private fun parentTurn(call: WorkToolCall, active: Boolean, lastUserSeq: Long?): ParentTurn = when {
        lastUserSeq != null && (call.seq ?: 0L) < lastUserSeq -> ParentTurn.Superseded
        active -> ParentTurn.Active
        else -> ParentTurn.Ended
    }

    /**
     * The files the chat's edit, delete and move calls touched, one row per resolved path with
     * summed counts and the status of the last call that took effect (`extractChangedFiles`, the
     * session source of `use-chat-changed-files.ts`). Only used outside a git repository: in one,
     * [chatChangedFiles] lists git's uncommitted files instead.
     */
    fun changedFiles(calls: List<WorkToolCall>, cwd: String): List<ChangedFile> {
        val byPath = LinkedHashMap<String, ChangedFile>()
        for (call in calls) {
            val kind = call.kind?.value ?: continue
            if (kind !in CHANGE_KINDS) continue
            val raw = toolCallPath(call)?.trim()
            if (raw.isNullOrEmpty()) continue
            val path = resolveFilePath(raw, cwd).trim()
            if (path.isEmpty()) continue
            val stat = describeToolCall(call).diffStat ?: LineStat(0, 0)
            val status = settledStatus(kind, call)
            val existing = byPath[path]
            byPath[path] = if (existing != null) {
                // A file this chat created stays created through later edits.
                val next = if (existing.status == ChangedFileStatus.Added && status == ChangedFileStatus.Modified) existing.status else status
                existing.copy(added = existing.added + stat.added, removed = existing.removed + stat.removed, status = next ?: existing.status)
            } else {
                ChangedFile(path = path, dir = dirName(path, cwd), added = stat.added, removed = stat.removed, status = status)
            }
        }
        return byPath.values.toList()
    }

    private val CHANGE_KINDS = setOf("edit", "delete", "move")

    /**
     * Every resolved path the chat's file-changing calls touched, both ends of a move and every file
     * of a multi-file edit included: the git rows the chat may claim. A failed call claims none
     * (`sessionTouchedPaths`, `use-chat-changed-files.ts:160-171`).
     */
    fun sessionTouchedPaths(calls: List<WorkToolCall>, cwd: String): Set<String> {
        val paths = LinkedHashSet<String>()
        for (call in calls) {
            if (call.kind?.value !in CHANGE_KINDS || call.status == ToolCallStatus.Failed) continue
            for (raw in toolCallChangedPaths(call)) {
                val path = resolveFilePath(raw, cwd)
                if (path.isNotEmpty()) paths += path
            }
        }
        return paths
    }

    /**
     * One row per path of `/git/status` in its order, with `/git/diff-stat`'s counts; a path the
     * stat does not list yet counts 0 (`gitChangedFiles`, `use-git-changed-files.ts:42-58`). A file
     * with staged and unstaged entries shows its working-tree state unless that is a plain edit.
     */
    fun gitChangedFiles(statuses: List<GitStatusEntry>, stat: GitDiffStat?): List<GitChangedFile> =
        statuses.groupBy { it.path }.map { (path, entries) ->
            val unstaged = entries.firstOrNull { !it.staged }?.status
            val staged = entries.firstOrNull { it.staged }?.status
            val status = when {
                unstaged != null && unstaged != GitFileStatus.Modified -> unstaged
                staged != null && staged != GitFileStatus.Modified -> staged
                else -> GitFileStatus.Modified
            }
            val counts = stat?.files?.get(path)
            GitChangedFile(path, FilesMapping.changedStatus(status), counts?.added ?: 0, counts?.removed ?: 0)
        }

    /**
     * The Changes list (`useChatChangedFiles`, `use-chat-changed-files.ts:184-210`): in a git
     * repository, the uncommitted files this chat touched, with git's status and line counts, so a
     * committed, discarded or deleted file drops out and files changed outside the chat never show.
     * Outside one, every file the chat touched. Nothing while git is still being read.
     */
    fun chatChangedFiles(calls: List<WorkToolCall>, cwd: String, git: GitChanges): Pair<List<ChangedFile>, ChangesSource> = when (git) {
        GitChanges.Unavailable -> changedFiles(calls, cwd) to ChangesSource.Session
        GitChanges.Loading -> emptyList<ChangedFile>() to ChangesSource.Git
        is GitChanges.Ready -> {
            val touched = sessionTouchedPaths(calls, cwd)
            git.files.mapNotNull { file ->
                val path = resolveFilePath(file.path, git.root)
                if (path !in touched) return@mapNotNull null
                ChangedFile(path = path, dir = dirName(path, git.root), added = file.added, removed = file.removed, status = file.status)
            } to ChangesSource.Git
        }
    }

    /**
     * What makes the Changes list worth reading again (`useGitChangedFiles` refresh triggers): a
     * file-changing or shell call settling, and the turn starting or ending. An agent's own
     * `git commit` touches no file the watcher sees, so a settled command counts too.
     */
    fun gitRefreshKey(model: TranscriptModel?, calls: List<WorkToolCall>): String {
        if (model == null) return ""
        val settled = calls.count { call ->
            (call.kind?.value in CHANGE_KINDS || call.kind?.value == "execute") && !call.isRunning
        }
        return "$settled:${activeTurn(model)}"
    }

    /**
     * A failed call changed nothing; a delete that has not completed has not removed the file
     * (`settledKind`). An edit with no old text created the file (`isFileCreation`).
     */
    private fun settledStatus(kind: String, call: WorkToolCall): ChangedFileStatus? {
        val status = call.status
        if (status == ToolCallStatus.Failed) return null
        if (kind == "delete" && status != ToolCallStatus.Completed) return null
        return when (kind) {
            "edit" -> if (isFileCreation(call)) ChangedFileStatus.Added else ChangedFileStatus.Modified
            "delete" -> ChangedFileStatus.Deleted
            else -> ChangedFileStatus.Renamed
        }
    }

    /** `added:removed:status`: equal while the file looks the same, so a later edit shows the blue dot again. */
    fun fileStamp(file: ChangedFile): String = "${file.added}:${file.removed}:${file.status?.name?.lowercase().orEmpty()}"

    /** POSIX-style normalization on a `/` path (`canonicalizePath`). */
    internal fun canonicalizePath(path: String): String {
        val p = path.replace(Regex("^([a-zA-Z]):")) { it.value.uppercase() }
        val driveRooted = Regex("^[a-zA-Z]:/").containsMatchIn(p)
        val unc = !driveRooted && p.startsWith("//")
        val rooted = driveRooted || unc || p.startsWith("/")
        val minLen = if (driveRooted) 1 else 0
        val out = ArrayList<String>()
        for (seg in p.split('/')) {
            if (seg.isEmpty() || seg == ".") continue
            if (seg == "..") {
                if (out.size > minLen && out.last() != "..") {
                    out.removeAt(out.size - 1)
                } else if (!rooted) {
                    out += ".."
                }
                continue
            }
            out += seg
        }
        val body = out.joinToString("/")
        return when {
            !rooted -> body
            driveRooted -> body
            unc -> "//$body"
            else -> "/$body"
        }
    }

    private fun normalizeCwd(cwd: String): String = canonicalizePath(cwd.replace('\\', '/'))

    /** Forward slashes, relative paths joined onto [cwd], then canonical (`resolveFilePath`). */
    internal fun resolveFilePath(path: String, cwd: String): String {
        val normalized = path.replace('\\', '/')
        val absolute = Regex("^[a-zA-Z]:/").containsMatchIn(normalized) || normalized.startsWith("/")
        val base = normalizeCwd(cwd)
        val joined = if (absolute || base.isEmpty()) normalized else "$base/$normalized"
        return canonicalizePath(joined)
    }

    /** The folder under [cwd] when the file sits there, else the full folder (`dirName`). */
    internal fun dirName(fullPath: String, cwd: String): String {
        val base = normalizeCwd(cwd)
        val prefix = if (base == "/") "/" else "$base/"
        val display = if (base.isNotEmpty() && fullPath.startsWith(prefix)) fullPath.substring(prefix.length) else fullPath
        val idx = display.lastIndexOf('/')
        return if (idx >= 0) display.substring(0, idx) else ""
    }

    // ---- the chrome ----------------------------------------------------------------------------

    /**
     * The work line and the Work sheet of the open chat. This client has no editor, so file
     * opening stays off. The Changes list reads [git] ([chatChangedFiles]). [seen] maps a file path
     * to the [fileStamp] it had when its diff was last opened. [background] is the newest list the
     * chat's live agent sent ([backgroundCommandsFor]).
     */
    fun work(
        model: TranscriptModel?,
        chat: ChatSummary?,
        agentLive: Boolean,
        canControl: Boolean,
        nowMs: Long,
        seen: Map<String, String> = emptyMap(),
        stopping: Set<String> = emptySet(),
        background: HeldBackgroundCommands? = null,
        agentName: String? = null,
        projection: WorkProjection? = model?.let(::project),
        entries: List<ComposerAgentEntry> = emptyList(),
        agentLogo: AgentLogoSpec? = null,
        git: GitChanges = GitChanges.Unavailable,
        discard: DiscardState = DiscardState(),
    ): ChatWorkUiState {
        if (model == null || projection == null) {
            return ChatWorkUiState(nowMs = nowMs, agentLive = agentLive, canOpenFiles = false, agentName = agentName)
        }
        val (listed, source) = chatChangedFiles(projection.calls, chat?.cwd.orEmpty(), git)
        val files = listed.map { it.copy(unseen = seen[it.path] != fileStamp(it)) }
        val calls = projection.calls.associateBy { it.toolCallId }
        val logos = subagentLogos(projection.calls, entries, agentLogo)
        val status = stripStatus(model, projection)
        val subagents = subagents(model, projection.calls, agentLive, canControl, nowMs, stopping, logos)
        val plan = runningPlan(model, status)
        return ChatWorkUiState(
            plan = plan,
            status = status,
            working = workingLine(model, status, plan, subagents),
            subagents = subagents,
            turnSeq = lastUserSeq(model),
            subagentLogos = logos,
            background = background?.commands.orEmpty().map { command ->
                val call = calls[command.toolCallId]
                BackgroundRow(command, output = call?.let(::commandOutput).orEmpty(), exitCode = call?.terminalExitCode)
            },
            changes = ChangesUiState(
                files = files,
                hidden = chat?.quick == true,
                source = source,
                canDiscard = canControl && git is GitChanges.Ready,
                turnActive = activeTurn(model),
                discarding = discard.running,
                discardError = discard.error,
            ),
            agentName = agentName,
            nowMs = nowMs,
            agentLive = agentLive,
            canOpenFiles = false,
        )
    }

    /**
     * What the turn does: while the turn runs, a short word for what runs now
     * ([stripWord]) and since when; once it ended on a failed step, that step. A turn that ended
     * well says nothing. The step's full sentence is in the transcript.
     */
    fun stripStatus(model: TranscriptModel, projection: WorkProjection): StripStatus {
        val timeline = projection.timeline
        val lastPrompt = timeline.indexOfLast { it is TimelineItem.Message && it.message.role == MessageRole.User && !it.message.steered }
        // More than one when a message was steered into the turn: a step from before it can still run.
        val parts = timeline.drop(lastPrompt + 1).filterIsInstance<TurnActivityItem>()
        val activity = parts.lastOrNull()
        // A first part that was only text has no activity, so the turn's own start is the prompt's.
        val promptAt = (timeline.getOrNull(lastPrompt) as? TimelineItem.Message)?.message?.timestamp?.takeIf { it > 0 }
        val startedAt = parts.firstOrNull()?.let { promptAt ?: it.startedAt }
        if (activeTurn(model)) {
            val tools = parts.flatMap { it.items }.mapNotNull { (it as? TimelineItem.Tool)?.tool }
            val running = tools.lastOrNull { it.isRunning && !it.planTool && !it.isSubagentCall }
            if (running != null) return StripStatus.Working(stripWord(running), running.timestamp)
            val subagents = tools.count { it.isSubagentCall && it.subagent?.activity == SubagentActivity.Running }
            if (subagents > 0) return StripStatus.Working(subagentsWorking(subagents), startedAt)
            val thinking = activity?.items?.lastOrNull() is TimelineItem.ThoughtGroup
            return StripStatus.Working(if (thinking) "Thinking" else WORKING, startedAt)
        }
        val failed = activity?.let { lastFailedStep(it.items) }
        return if (failed != null) StripStatus.Failed(failedStripText(failed.line)) else StripStatus.Idle
    }

    /**
     * The background commands to show: the newest list from the chat's live agent, between the
     * `list_agents` snapshot and the live `background_commands` events (`newerBackgroundCommands`,
     * `background-commands.ts`). A chat with no live agent has none: they end with it.
     */
    fun backgroundCommandsFor(liveAgent: AgentId?, vararg lists: HeldBackgroundCommands?): HeldBackgroundCommands? {
        if (liveAgent == null) return null
        return lists.filterNotNull().filter { it.agentId == liveAgent }.maxByOrNull { it.revision }
    }

    private const val WORKING = "Working"

    /** "2 subagents working" (v2 `F3`). */
    fun subagentsWorking(count: Int): String = if (count == 1) "1 subagent working" else "$count subagents working"

    /**
     * The strip's word for a running step: the verb of its kind, never its arguments, so it never
     * cuts ("Running tests", "Editing", "Searching"). A command names what kind of run it is when
     * its first words say so.
     */
    fun stripWord(call: WorkToolCall): String = when (call.kind?.value) {
        "execute" -> commandWord(describeToolCall(call).primary)
        "read" -> "Reading"
        "edit" -> if (isFileCreation(call)) "Creating" else "Editing"
        "delete" -> "Deleting"
        "move" -> "Moving"
        "search" -> "Searching"
        "fetch" -> "Fetching"
        "think" -> "Thinking"
        else -> WORKING
    }

    // ---- json ----------------------------------------------------------------------------------

    private fun JsonObject.string(key: String): String? =
        (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim()?.ifEmpty { null }

    private fun JsonObject.long(key: String): Long? = (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.doubleOrNull?.toLong()

    private fun firstLine(text: String?): String? = text?.lineSequence()?.map { it.trim() }?.firstOrNull { it.isNotEmpty() }

    private fun lastLine(text: String?): String? = text?.lineSequence()?.map { it.trim() }?.lastOrNull { it.isNotEmpty() }
}

/**
 * The checkout's uncommitted files (`GitChangedFiles`, `use-git-changed-files.ts:20-27`). Loading
 * until `/git/status` and `/git/diff-stat` both answered; unavailable when the chat has no folder or
 * status failed (not a repository); [Ready.root] is the repository root the paths are relative to.
 */
sealed interface GitChanges {
    data object Loading : GitChanges

    data object Unavailable : GitChanges

    data class Ready(val root: String, val files: List<GitChangedFile>) : GitChanges
}

/** One uncommitted file; [path] is relative to the repository root. */
data class GitChangedFile(val path: String, val status: ChangedFileStatus, val added: Int, val removed: Int)

/** "Discard all" in flight, or how the last one failed. */
data class DiscardState(val running: Boolean = false, val error: String? = null)
