package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import kotlinx.serialization.json.JsonElement

/**
 * The agent-work input model: what the session store holds for one chat, reduced to the fields the
 * work rows read. The wiring unit maps the store's messages and tool calls onto these; every pure
 * function in this package works on them, so the grouping is testable without Compose.
 *
 * Web source: `stores/acp-store` `ChatMessage` and `lib/acp-api` `ToolCall` (the store-stamped
 * fields `timestamp`, `seq`, `subagent`, `terminalOutput` sit on top of ACP's `ToolCall`).
 */
enum class MessageRole { User, Agent, Thought }

/** One block of a message. Only text renders as prose; anything else is media (`hasMediaContent`). */
@Immutable
sealed interface MessageBlock {
    data class Text(val text: String) : MessageBlock

    /** An image, audio, resource or link block, by its ACP `type`. */
    data class Media(val type: String) : MessageBlock
}

@Immutable
data class WorkMessage(
    val id: String,
    val role: MessageRole,
    val blocks: List<MessageBlock>,
    /** Arrival time in epoch ms; 0 when unknown. */
    val timestamp: Long = 0,
    /** Monotonic arrival seq, or null for history persisted before seq existed. */
    val seq: Long? = null,
    val streaming: Boolean = false,
    /** It joined the turn that was running, so it opens none (`ChatMessage.steered`). */
    val steered: Boolean = false,
) {
    /** The host names a message anew when it reads it from its log. Where the message starts stays. */
    val cardId: String get() = seq?.let { "seq:$it" } ?: id

    companion object {
        fun text(
            id: String,
            role: MessageRole,
            text: String,
            timestamp: Long = 0,
            seq: Long? = null,
            streaming: Boolean = false,
        ) = WorkMessage(id, role, listOf(MessageBlock.Text(text)), timestamp, seq, streaming)
    }
}

/** How a subagent's record says it is doing (`@shared/types/subagent` `activity`). */
enum class SubagentActivity { Running, RequiresAction, Idle, Unknown }

/** Why an idle subagent ended (`SubagentEndReason`). */
enum class SubagentEndReason { Completed, Failed, Cancelled, Unexplained }

/** A subagent's settled or live state as its row shows it (`SubagentStatus`). */
enum class SubagentStatus { Running, Done, Failed, Stopped }

/**
 * The host's canonical record on a subagent dispatch (`ToolCall.subagent`). Only the fields the
 * rows read. [detail] and [toolCount] are the row's detail line inputs the wiring unit derives
 * (`subagentDetail`, `subagent-strip.ts:335-364`): its newest child call or text line while
 * running, else the error or the first line of the result.
 */
@Immutable
data class SubagentInfo(
    val title: String,
    val activity: SubagentActivity = SubagentActivity.Running,
    val endReason: SubagentEndReason = SubagentEndReason.Completed,
    val background: Boolean = false,
    /** `caps.liveProgress`: the source reports progress live and holds `running` across turns. */
    val liveProgress: Boolean = false,
    /** `caps.stop === 'session-cancel'` with agent and session ids: the phone sheet offers Stop. */
    val canStop: Boolean = false,
    /** Host start stamp in epoch ms (`startedAt`); null falls back to the call's arrival. */
    val startedAt: Long? = null,
    val endedAt: Long? = null,
    /** The agent's own total (`usage.durationMs`). */
    val usageDurationMs: Long? = null,
    /** The child agent's display name, for an orchestrated run. */
    val agentName: String? = null,
    /** The detail line under the title; null shows the title alone. */
    val detail: String? = null,
    val detailFailed: Boolean = false,
)

/** Host-computed add/remove counts of a restored edit (`ToolCall.diffStat`). */
@Immutable
data class LineStat(val added: Int, val removed: Int)

@Immutable
data class WorkToolCall(
    val toolCallId: String,
    val title: String? = null,
    val kind: ToolKind? = null,
    val status: ToolCallStatus? = null,
    val content: List<ToolCallContent> = emptyList(),
    val locations: List<ToolCallLocation> = emptyList(),
    val rawInput: JsonElement? = null,
    val rawOutput: JsonElement? = null,
    val meta: JsonElement? = null,
    /** Store arrival stamp in epoch ms. */
    val timestamp: Long? = null,
    val seq: Long? = null,
    /** A subagent dispatch: the host attached its record. */
    val subagent: SubagentInfo? = null,
    /** A call that steers existing subagents (`subagentControl`). */
    val subagentControl: Boolean = false,
    /** Restored edits carry their counts here instead of diff content. */
    val diffStat: LineStat? = null,
    val terminalOutput: String? = null,
    val terminalExitCode: Int? = null,
    /** A subagent's own call: it shows inside its dispatch card, not in the timeline. */
    val parentToolCallId: String? = null,
    /** A restored durable file-change summary: feeds the changed-files list only. */
    val restoredSummary: Boolean = false,
    /** A plan or todo write (`isPlanToolCall`): the plan bar shows it instead of a card. */
    val planTool: Boolean = false,
    /**
     * For a `subagent_start` call: the dispatch id of the run it launched
     * (`subagentDispatchId(subagentStartRunId(tool))`). The dispatch card stands for both.
     */
    val startedDispatchId: String? = null,
    /** The settle time the client saw live; only then does the row show a duration. */
    val observedEndedAt: Long? = null,
    /** Answer line of an answered `ask_user` (`askUserAnswerLine`); [answerCancelled] reads muted. */
    val answerLine: String? = null,
    val answerCancelled: Boolean = false,
)

/** A durable agent-switch marker (`AgentSwitchRecord`). */
@Immutable
data class AgentSwitch(val id: String, val timestamp: Long, val seq: Long? = null)

/** What the turn grouping emits: plain timeline rows or one turn's activity. */
@Immutable
sealed interface TurnTimelineItem {
    val key: String
}

/** `TimelineItem` (`components/chat/chat-timeline.ts:8-30`). */
@Immutable
sealed interface TimelineItem : TurnTimelineItem {
    data class Message(
        override val key: String,
        val message: WorkMessage,
        /** True when this visible reply ends its turn. */
        val isTurnTail: Boolean = false,
        /** All agent narration in the turn, for the turn-level copy action. */
        val turnText: String? = null,
    ) : TimelineItem

    data class Tool(override val key: String, val tool: WorkToolCall) : TimelineItem

    data class ThoughtGroup(override val key: String, val messages: List<WorkMessage>) : TimelineItem

    data class Switch(override val key: String, val switch: AgentSwitch) : TimelineItem

    data class Worktree(override val key: String, val progressId: String) : TimelineItem

    data class Reload(override val key: String) : TimelineItem
}

/** `TurnActivityItem` (`chat-timeline.ts:32-40`). */
@Immutable
data class TurnActivityItem(
    override val key: String,
    val items: List<TimelineItem>,
    val active: Boolean,
    val durationMs: Long?,
    val attentionRequired: Boolean,
    val hasFinalResponse: Boolean,
    /** The prompt's arrival in epoch ms: a live turn counts up from it. */
    val startedAt: Long? = null,
) : TurnTimelineItem

/** Where a turn stands (`ParentTurn`): running, the latest ended turn, or followed by a newer one. */
enum class ParentTurn { Active, Ended, Superseded }
