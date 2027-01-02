package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.sentAttachments
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AvailableCommand
import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ElicitationOption
import dev.usetroupe.android.core.model.InstallField
import dev.usetroupe.android.core.model.InstallNextStep
import dev.usetroupe.android.core.model.InstallReview
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PlanEntry
import dev.usetroupe.android.core.model.QuestionOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.UsageCost
import kotlinx.serialization.json.JsonElement

/**
 * One chat's renderable transcript: the shape the chat screen maps onto Compose.
 *
 * It is built from two sources, in this order:
 * 1. the cached render of the last events, so a chat opens before the host answers;
 * 2. the host tail page, then the live `subscribe` stream ([TranscriptFold]).
 *
 * [items] is ordered by log seq. [turns] is the same list split at each user message: a UI
 * renders one turn block at a time, with [Turn.state] deciding the spinner, the queued
 * follow-up hint and the error row. Plan cards, errors and permission cards sit in the turn
 * they arrived in.
 */
data class TranscriptModel(
    val chatId: SessionId,
    val agentId: AgentId? = null,
    val title: String? = null,
    val items: List<TranscriptItem> = emptyList(),
    val runState: RunState = RunState.Idle,
    /** Compaction and retry lines under the working row (`opencodeStatusLine` in the React client). */
    val notices: List<Notice> = emptyList(),
    val lastError: TranscriptError? = null,
    /** The last applied log seq within [logEpoch]; the cursor to resume from (protocol.md §4.1). */
    val lastSeq: Long = 0,
    val logEpoch: String? = null,
    /** A `get_session_payload_before` page can still be fetched above [items]. */
    val hasOlder: Boolean = true,
    /** The model is the cached render: the host tail has not arrived yet. */
    val fromCache: Boolean = false,
    /** Drawn as the chat was left: what the host logged since then has not all arrived. */
    val catchingUp: Boolean = false,
    /** `not_found` from the host: the chat no longer exists; the screen offers a new chat. */
    val gone: Boolean = false,
    /** Turn ids already ended in this model: a replayed `prompt_complete` for one of them is a no-op. */
    val completedTurns: Set<TurnId> = emptySet(),
    /** The open turn: `user_prompt` seen and no `prompt_complete` yet, or named by the history page (`turnActive`). */
    val openTurn: TurnId? = null,
    /** `agent_working.working`: busy outside a prompt turn. */
    val agentWorking: Boolean = false,
    /**
     * What the host's `chat_activity` says of this chat, null until it does. True: something works on it, also a turn
     * whose start this phone did not see. False: nothing does. `agent_working` is live only, so its end can be missed,
     * and text written after a turn has no other end: both are over then.
     */
    val hostWorks: Boolean? = null,
    /** The last turn ended because the user stopped it (`prompt_complete` `stopReason` `cancelled`); a new prompt clears it. */
    val stopped: Boolean = false,
    /** The newest `background_commands` list heard live. */
    val backgroundCommands: HeldBackgroundCommands? = null,
    /** Agent questions waiting for an answer, oldest first. Not drawn in the timeline. */
    val pendingQuestions: List<QuestionCard> = emptyList(),
    /** MCP elicitations waiting for an answer, oldest first. Not drawn in the timeline. */
    val pendingElicitations: List<ElicitationCard> = emptyList(),
    /** Connectors agents ask to install, oldest first. Not drawn in the timeline. */
    val pendingInstalls: List<InstallCard> = emptyList(),
    /** How the newest install request ended, until the next prompt; null after a refusal. */
    val installEnded: InstallEnded? = null,
    /**
     * Permission requests the host still holds that this chat's log does not carry: a host ticket
     * or approval raised before the chat opened, restored from the subscribe reply's
     * `pendingPermissions` (`src-tauri/src/web/ws/subscribe.rs` `attach_pending_prompts`). They
     * join [pendingPermissions] unless an item for the same request is in [items].
     */
    val restoredPermissions: List<PermissionCard> = emptyList(),
    /**
     * The agent's slash commands: the newest `commands_update`, else the restored
     * `MaterializedSessionPayload.commands`. Null until either says, so "none" and "not heard yet" differ.
     */
    val commands: List<AvailableCommand>? = null,
    /** The agent's context window as it last reported it; null until it does. */
    val usage: ContextUsage? = null,
    /** Where in the log [usage] was reported; an older report never replaces it. `0` when unknown. */
    val usageSeq: Long = 0,
    /** Where in the log the agent last wrote its plan ([TranscriptItem.Plan]) or took it back; as [usageSeq]. */
    val planSeq: Long = 0,
    /** The session this chat continues after an in-chat agent switch (`SessionPayloadMetadata.continuedFrom`). */
    val continuedFrom: SessionId? = null,
    /** Agent-switch markers: this chat's own, then those of the earlier sessions it shows ([earlier]). */
    val switches: List<SwitchMarker> = emptyList(),
    /** The earlier session of a switched conversation, drawn above this chat's own items ([SwitchChain]). */
    val earlier: EarlierPart? = null,
) {
    /** A page above [items] can still load: this chat's own, or one of the session it continues. */
    val canLoadOlder: Boolean
        get() = hasOlder || SwitchChain.nextEarlierStep(this) != null

    /** The transcript split at each user message that opened a turn (a steered one did not); items before the first prompt form a leading turn. */
    val turns: List<Turn>
        get() = turnsOf(items, completedTurns, runState)

    val lastTurn: Turn? get() = turns.lastOrNull()

    /** Permission cards waiting for an answer, oldest first, then the restored ones the log lacks. */
    val pendingPermissions: List<PermissionCard>
        get() {
            val waiting = items.mapNotNull { item -> (item as? TranscriptItem.Permission)?.takeIf { it.answeredBy == null }?.card }
            if (restoredPermissions.isEmpty()) return waiting
            val inLog = items.mapNotNullTo(HashSet()) { (it as? TranscriptItem.Permission)?.card?.requestId }
            return waiting + restoredPermissions.filter { it.requestId !in inLog }
        }

    /** The agent asked for something and goes on when it has the answer. */
    val waitsForAnswer: Boolean
        get() = pendingPermissions.isNotEmpty() || pendingQuestions.isNotEmpty() || pendingElicitations.isNotEmpty() || pendingInstalls.isNotEmpty()

    /** True while the agent is writing, thinking or running a tool. */
    val busy: Boolean
        get() = runState == RunState.Running ||
            hostWorks != false && items.any { (it is TranscriptItem.AssistantText && it.streaming) || (it is TranscriptItem.Thought && it.streaming) }

    /** The line above the composer while a turn runs, e.g. "Compacting context". */
    val statusLine: String?
        get() = notices.lastOrNull { it.kind != NoticeKind.Error }?.text

    internal companion object {
        @Suppress("UNUSED_PARAMETER")
        fun turnsOf(items: List<TranscriptItem>, completed: Set<TurnId>, runState: RunState): List<Turn> {
            val turns = ArrayList<Turn>()
            var id: TurnId? = null
            var buffer = ArrayList<TranscriptItem>()

            fun flush(isLast: Boolean) {
                if (buffer.isEmpty() && id == null) return
                val state = when {
                    // A failure outranks "completed": the error row belongs to the turn that failed.
                    isLast && runState == RunState.Failed -> TurnState.Failed
                    isLast && runState == RunState.Running -> TurnState.Running
                    else -> TurnState.Complete
                }
                turns.add(Turn(id, buffer.toList(), state))
                buffer = ArrayList()
            }

            for (item in items) {
                if (item is TranscriptItem.UserMessage && !item.steered) {
                    flush(isLast = false)
                    id = item.turnId
                }
                buffer.add(item)
            }
            flush(isLast = true)
            return turns
        }
    }
}

/** Where one chat's turn stands. */
enum class RunState { Idle, Running, NeedsInput, Failed }

/** One prompt turn: the user's message and everything the agent answered until the next prompt. */
data class Turn(
    val id: TurnId?,
    val items: List<TranscriptItem>,
    val state: TurnState,
)

enum class TurnState { Running, Complete, Failed }

/**
 * Everything the chat timeline draws, in log order.
 *
 * The `atMs` stamps feed the turn and tool durations. A restored history page carries the host's
 * `timestamp` (the first record of the run, `session_payload.rs`); a live event carries none, so
 * the stamp is this device's arrival time, as the web client stamps `Date.now()` on receipt
 * (`acp-store/slices/transcript.ts`). Cached and snapshot replays are not live, so their items
 * stay `0`, which the UI reads as "no duration".
 */
sealed interface TranscriptItem {
    /** Identity used to fold a repeated event and to key the Compose list. */
    val key: String
    val seq: Long

    /** Whether the host counts this item as a message when it pages the history. */
    val isMessage: Boolean get() = this is UserMessage || this is AssistantText || this is Thought

    /**
     * The host echo of an accepted prompt (`user_prompt`); [key] is `turn:<turnId>`. [blocks] are what
     * the bubble shows, not what the agent got (`wireBlocksToDisplay`), and [text] is theirs.
     */
    data class UserMessage(
        override val key: String,
        override val seq: Long,
        val turnId: TurnId?,
        val blocks: List<ContentBlock>,
        val text: String,
        /** When the prompt arrived, in epoch ms; `0` when unknown (see [TranscriptItem]). */
        val atMs: Long = 0,
        /**
         * A summary-only handoff prompt: its turn is real but it has no text of its own to draw
         * (`session_payload.rs` `MaterializedChatMessage.handoff_boundary`).
         */
        val handoffBoundary: Boolean = false,
        /** The skills a wire prompt framed, by name (`DisplayPrompt.skillPaths`). */
        val skillPaths: Map<String, String> = emptyMap(),
        /** It joined the turn that was running (`user_steer`), so it is never the prompt of a turn. */
        val steered: Boolean = false,
    ) : TranscriptItem {
        /** Kept, so the same bytes stay one object however often the rows are made again. */
        val attachments: List<SentAttachment> by lazy { sentAttachments(blocks) }
    }

    /** Streamed visible reply text (`message_chunk` role `agent`); chunks with one [messageId] are one bubble. */
    data class AssistantText(
        override val key: String,
        override val seq: Long,
        val messageId: String?,
        val text: String,
        val streaming: Boolean,
        /** When the first chunk arrived, in epoch ms; later chunks keep it. `0` when unknown. */
        val atMs: Long = 0,
        /** What the agent sent beside words, in order: pictures, clips and files. */
        val media: List<ContentBlock> = emptyList(),
    ) : TranscriptItem {
        /** Kept, as [UserMessage.attachments] are. */
        val attachments: List<SentAttachment> by lazy { sentAttachments(media) }
    }

    /** Streamed reasoning (`message_chunk` role `thought`). Collapsed by default in the UI. */
    data class Thought(
        override val key: String,
        override val seq: Long,
        val messageId: String?,
        val text: String,
        val streaming: Boolean,
        /** When the first chunk arrived, in epoch ms; later chunks keep it. `0` when unknown. */
        val atMs: Long = 0,
    ) : TranscriptItem

    /**
     * A tool card (`tool_call` + `tool_call_update`). [added]/[removed] are the line counts
     * computed from the diffs; a restored history card carries the host's diff stat instead
     * and no diff text.
     */
    data class ToolCall(
        override val key: String,
        override val seq: Long,
        val toolCallId: String,
        val title: String,
        val kind: ToolKind,
        val status: ToolCallStatus,
        val locations: List<ToolCallLocation> = emptyList(),
        val diffs: List<FileDiff> = emptyList(),
        val added: Long = 0,
        val removed: Long = 0,
        val restored: Boolean = false,
        /** Text a subagent wrote into this dispatch card (`_meta["termul/subagent"]`). */
        val subagentText: String? = null,
        /** The card's ACP `content` as last sent, diffs included; empty on a restored card. */
        val content: List<ToolCallContent> = emptyList(),
        val rawInput: JsonElement? = null,
        val rawOutput: JsonElement? = null,
        /** ACP `_meta`: the host's subagent record (`termul/subagent`), Claude's tool name and parent. */
        val meta: JsonElement? = null,
        /** When the card first arrived, in epoch ms; updates keep it. `0` when unknown. */
        val atMs: Long = 0,
        /**
         * When this device saw the card settle, in epoch ms. Set only by a live update that moves a
         * running card to completed or failed, so a restored or replayed card shows no duration
         * (`ToolCallCard.tsx:329-342`).
         */
        val endedAtMs: Long? = null,
    ) : TranscriptItem

    /** The agent's plan; newest wins, an empty plan removes the card (`plan_update`). */
    data class Plan(
        override val seq: Long,
        val entries: List<PlanEntry>,
        override val key: String = KEY,
    ) : TranscriptItem {
        companion object {
            const val KEY: String = "plan"
        }
    }

    /** A non-fatal agent failure (`agent_error`), drawn where it happened. */
    data class Error(
        override val key: String,
        override val seq: Long,
        val message: String,
        val code: Long? = null,
        val providerCode: String? = null,
    ) : TranscriptItem

    /** A permission card. [answeredBy] is set from `permission_resolved`, not from this device's reply. */
    data class Permission(
        override val key: String,
        override val seq: Long,
        val card: PermissionCard,
        val answeredBy: String? = null,
    ) : TranscriptItem
}

/**
 * One agent-switch marker: a history page's `MaterializedAgentSwitch` (`session_payload.rs`, key
 * `switch:seq-<n>`) or the live `agent_switch` event under the same seq (`acp/manager/history.rs`).
 * It sits on the session switched away from; [newSessionId] continues the conversation.
 */
data class SwitchMarker(
    val key: String,
    val seq: Long,
    val fromConfigId: String,
    val toConfigId: String,
    val newSessionId: SessionId,
    val summaryText: String,
    /** The record's time in epoch ms; `0` when unknown. */
    val atMs: Long = 0,
)

/**
 * The earlier session of a switched conversation, shown above the chat's own items. Its items and
 * markers are rekeyed `switch-splice:<session>:<key>` with their seqs moved [seqOffset] below the
 * chat's, the PWA's `spliceSwitchTranscript` convention (`stores/acp-store/helpers.ts`).
 */
data class EarlierPart(
    val sessionId: SessionId,
    val seqOffset: Long,
    /** The original seq of its oldest loaded message: the next `_before` page's anchor. */
    val beforeSeq: Long?,
    val hasOlder: Boolean,
    /** The session this one continues in turn, from its own tail page. */
    val continuedFrom: SessionId?,
    /** The chat and every earlier session already shown, so a corrupt cycle stops. */
    val visited: Set<SessionId>,
)

/** A file change inside a tool card, as ACP sends it (`ToolCallContent.Diff`). */
data class FileDiff(
    val path: String,
    val oldText: String? = null,
    val newText: String,
) {
    /** Lines the edit adds, without a trailing-newline phantom line. */
    val addedLines: Long get() = lineCount(newText)

    /** Lines the edit removes; a new file removes nothing. */
    val removedLines: Long get() = lineCount(oldText)

    companion object {
        internal fun lineCount(text: String?): Long {
            if (text.isNullOrEmpty()) return 0
            val newlines = text.count { it == '\n' }
            return if (text.endsWith("\n")) newlines.toLong() else (newlines + 1).toLong()
        }
    }
}

/** One waiting permission card, the shape both the event and the pending lists give (`permission_request`). */
data class PermissionCard(
    val requestId: String,
    val sessionId: SessionId,
    val agentId: AgentId?,
    val title: String,
    val kind: ToolKind,
    val toolCallId: String?,
    val options: List<PermissionOption>,
    val turnId: TurnId? = null,
    val seq: Long = 0,
    /** The plan the agent asks to start with, in its Markdown; null for every other request. */
    val plan: String? = null,
) {
    /** A host browser-consent ticket (`requestId` starts `host:`): no agent, no tool call id. */
    val isHostTicket: Boolean get() = requestId.startsWith("host:")

    /** The option a single tap on "Allow" picks: `allow_once`, else the first allow, else none. */
    val allowOption: PermissionOption?
        get() = options.firstOrNull { it.kind.value == "allow_once" }
            ?: options.firstOrNull { it.kind.value.startsWith("allow") }

    /** The option "Deny" picks: `reject_once`, else the first reject. */
    val denyOption: PermissionOption?
        get() = options.firstOrNull { it.kind.value == "reject_once" }
            ?: options.firstOrNull { it.kind.value.startsWith("reject") }
}

/**
 * One agent question waiting for an answer, the shape both `question_request` and the
 * `pendingQuestions` lists give (`events.rs` `AskUserQuestionEvent`). It leaves when its agent
 * withdraws it (`question_cancelled`), when that agent's turn ends (`prompt_complete`, which
 * releases the host ticket, `web/sink/tickets.rs`), when this device's answer lands, or when a
 * later pending list leaves it out. [seq] is the log seq it arrived at, `0` when it came from a
 * pending list.
 */
data class QuestionCard(
    val questionId: String,
    val sessionId: SessionId,
    val agentId: AgentId,
    val question: String,
    val options: List<QuestionOption>,
    /** One typed answer is allowed next to the options (`ask_user` only). */
    val allowFreeText: Boolean = false,
    /** More than one option may be picked. */
    val multiSelect: Boolean = false,
    val seq: Long = 0,
)

/**
 * One MCP elicitation waiting for an answer, the shape both `elicitation_request` and the
 * `pendingElicitations` lists give (`events.rs` `ElicitationRequestEvent`). The host sends no
 * event for an answer (`web/permissions/elicitations.rs`), so it leaves when that agent's turn
 * ends (`prompt_complete` releases the host ticket, `web/sink/tickets.rs` `release_turn_tickets`), when this
 * device's answer lands, or when a later pending list leaves it out. [seq] is the log seq it
 * arrived at, `0` when it came from a pending list.
 */
data class ElicitationCard(
    val requestId: String,
    val sessionId: SessionId,
    val agentId: AgentId,
    /** What the agent asks, shown above the form or the link. */
    val message: String,
    val ask: ElicitationAsk,
    val seq: Long = 0,
)

/**
 * One `mcp_install_request` waiting for an answer: an agent wants to add a connector. The host sends
 * it again to change it, and `mcp_install_resolved` takes it down on every device.
 */
data class InstallCard(
    val requestId: String,
    val sessionId: SessionId,
    val agentId: AgentId,
    val name: String,
    val title: String,
    val transport: String?,
    val fields: List<InstallField>,
    /** What will run. Null until the reader asked for it with the fields filled in. */
    val review: InstallCardReview?,
    /** The host's sentence about the last answer, such as an expired review. */
    val error: String?,
)

/** A review an approval can name. */
data class InstallCardReview(val view: InstallReview, val planId: String, val launchDigest: String)

/** `mcp_install_resolved` of a request that was not refused. */
data class InstallEnded(
    val requestId: String,
    /** `installed`, `already_exists`, `error` or `unsupported`; [UNSEEN] when nobody told this phone. */
    val outcome: String,
    val name: String?,
    /** The connector's id in the list. */
    val connectorId: String?,
    val nextSteps: List<InstallNextStep>,
    val signInNeeded: Boolean,
) {
    companion object {
        /** The request ended while this phone was away: the host says how only once, to who listens. */
        const val UNSEEN = "unseen"
    }
}

/** What an elicitation asks the user to do. */
sealed interface ElicitationAsk {
    /**
     * Fill in [fields]. The accepted answer is a JSON object keyed by [FormField.name], each value
     * typed per [FormField.kind]; an unanswered optional field is left out (`ElicitationPrompt.tsx`
     * `submit`). With [allowOther], a choice field also takes a typed answer outside its options.
     */
    data class Form(val fields: List<FormField>, val allowOther: Boolean) : ElicitationAsk

    /** Open [url], which the host checked is safe to open on a remote device, then accept or decline. */
    data class Url(val url: String) : ElicitationAsk
}

/** One field of an [ElicitationAsk.Form] (`events.rs` `ElicitationField`). */
data class FormField(
    val name: String,
    val kind: FormFieldKind,
    val required: Boolean,
    val title: String? = null,
    /** The question or help text under the label. */
    val description: String? = null,
    /** The choices of a [FormFieldKind.Choice] or [FormFieldKind.MultiChoice] field. */
    val options: List<ElicitationOption> = emptyList(),
) {
    /** The header chip: the title, else the field name (`ElicitationPrompt.tsx`). */
    val label: String get() = title?.takeIf { it.isNotBlank() } ?: name
}

/** What a [FormField] takes, and the JSON type its answer goes back as. */
enum class FormFieldKind {
    /** A JSON string. */
    Text,

    /** A finite JSON number. */
    Number,

    /** A whole JSON number. */
    Integer,

    /** A JSON boolean. */
    Bool,

    /** One option's value, as a JSON string. */
    Choice,

    /** Some options' values, as a JSON array of strings. */
    MultiChoice,

    /** A kind a newer host sent that this app does not know. */
    Unknown,
}

/**
 * The tokens in the agent's context window ([used] of [size]) and what the session cost so far, when
 * the agent says (`usage_update`).
 */
data class ContextUsage(val used: Long, val size: Long, val cost: UsageCost? = null)

/** A status line under the working row. */
data class Notice(val kind: NoticeKind, val text: String)

enum class NoticeKind { Compaction, Retry, Error }

/** Why the last turn failed, from `prompt_complete.error` or a history `lastTurnError`. */
data class TranscriptError(
    val message: String,
    val code: Long? = null,
    val providerCode: String? = null,
)

/** One agent's background commands in a chat as of [revision] (`HeldBackgroundCommands` in the web store). */
data class HeldBackgroundCommands(val agentId: AgentId, val revision: Long, val commands: List<BackgroundCommand>) {
    /** Of two lists, [next] from another agent replaces this one; from the same agent the higher revision wins. */
    fun newer(next: HeldBackgroundCommands?): HeldBackgroundCommands =
        if (next == null || (next.agentId == agentId && next.revision <= revision)) this else next
}
