package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.promptCopyText
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.feature.chat.transcript.media.MediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem

/**
 * Everything the chat transcript draws. Plain immutable data: the wiring unit maps the session
 * store onto it (`useAcpStore` messages, `agentSwitches`, history head, older-history phase).
 *
 * Ephemeral view state stays inside the screen: scroll position and follow, the open actions
 * sheet, select-text mode, copied ticks and the fullscreen table.
 */
@Immutable
data class ChatTranscriptUiState(
    /** The chat these rows are of; null on a screen that shows only one. */
    val chatId: String? = null,
    val phase: ChatPhase = ChatPhase.Ready,
    /** Rows oldest first. Keys must be stable across updates. */
    val rows: List<TranscriptRow> = emptyList(),
    /** The turn is running but no row exists yet: shows the transcript instead of the hero. */
    val runningIndicator: Boolean = false,
    val olderHistory: OlderHistory = OlderHistory(),
    val hero: EmptyHero = EmptyHero(projectName = null),
    /** The chat keeps notes: "Save to Notes" shows in the sheet and the select hint. */
    val notesEnabled: Boolean = false,
    /** The chat has a working directory: local paths in replies become editor links. */
    val filePathLinks: Boolean = true,
    /**
     * A user message offers Edit, which puts it back in this screen's composer. Off on a view-only
     * link and while a turn runs.
     */
    val editEnabled: Boolean = true,
    /** The chat's agent: names the thinking row and marks a reply's quote in the actions sheet. */
    val agent: TranscriptAgent? = null,
    /** The turn waits for its first reply text or step (mockup `c-thinking`); null otherwise. */
    val thinking: Thinking? = null,
    /**
     * The draft "Start a new chat with this context" fills Home's composer with: this chat's title and
     * its last prompt. Null when neither is known.
     */
    val newChatDraft: String? = null,
    /** The computer the chat runs on, for "This chat ended on <computer>"; null reads "your computer". */
    val hostName: String? = null,
    /**
     * A message is back in the composer for Edit and resend (v2 G2): the transcript's foot says
     * what sending it does.
     */
    val editing: Boolean = false,
    /** Where the paths in the agent's words lead; null while the chat's computer is not known. */
    val place: MediaPlace? = null,
) {
    /** The key of the message the host has not echoed yet: always the last row. */
    val pendingKey: String? get() = (rows.lastOrNull() as? TranscriptRow.User)?.takeIf { it.pending }?.key
}

/** The agent a chat runs (`ChatSummary.agentConfigId` resolved against the agent list). */
@Immutable
data class TranscriptAgent(val name: String, val logo: AgentLogoSpec)

/**
 * The thinking row under the user's message. [startedAtMs] is the prompt's arrival in epoch ms
 * (the `user_prompt` event, `crates/troupe-protocol/src/ws/payloads.rs`, folded into
 * `TranscriptItem.UserMessage.atMs`); null when unknown, and the row shows no time. [step] is what
 * the message waits for.
 */
@Immutable
data class Thinking(val startedAtMs: Long?, val step: ThinkingStep = ThinkingStep.Replying)

/** What a message without an answer waits for, in the order it can happen. */
@Immutable
sealed interface ThinkingStep {
    /** The phone is not connected to the computer: the message goes out when it is. */
    data object Connecting : ThinkingStep

    /** No agent has the message yet: [agent], null when unknown, is starting for it. */
    data class StartingAgent(val agent: TranscriptAgent?) : ThinkingStep

    /** The chats the message names are being read for it. */
    data object ReadingChats : ThinkingStep

    /** The agent starts once the computer has said which connectors there are, which takes long. */
    data object ReadingConnectors : ThinkingStep

    data object Replying : ThinkingStep
}

/** The full-screen states before a transcript exists (`AgentChatPanel.tsx:100-125,814-856`). */
@Immutable
sealed interface ChatPhase {
    data object Ready : ChatPhase

    data object Restoring : ChatPhase

    data class RestoreFailed(val message: String) : ChatPhase

    data object SessionGone : ChatPhase
}

/** A failed or gone chat can't take a message, so the screen drops its composer (mockup `c-chat-error`). */
val ChatPhase.showsComposer: Boolean
    get() = this !is ChatPhase.RestoreFailed && this != ChatPhase.SessionGone

/** Older-history paging (`OlderHistoryBanner.tsx`, `ChatMessageList.tsx:308-327`). */
@Immutable
data class OlderHistory(
    val phase: OlderHistoryPhase = OlderHistoryPhase.Idle,
    /** The first message of the chat is loaded: nothing older to fetch. */
    val atHead: Boolean = true,
)

enum class OlderHistoryPhase { Idle, Loading, Error }

/** The empty chat hero (`chat-start.tsx:71-110`). [quick] is a chat with no project. */
@Immutable
data class EmptyHero(val projectName: String?, val quick: Boolean = false)

@Immutable
sealed interface TranscriptRow {
    /** Stable LazyColumn key. */
    val key: String

    /**
     * A user message. [text] is the prompt in display form: its pills are sentinel tokens, which the
     * bubble draws and [editText] carries back into the composer. [copyText] is the readable text
     * Copy, Share and a quote take (`ChatMessage.tsx:458-464`). A message may be [attachments] alone.
     */
    @Immutable
    data class User(
        override val key: String,
        val messageId: String,
        val text: String,
        val copyText: String = promptCopyText(text),
        val editText: String = text,
        /** Another agent wrote it: a subagent's prompt reads "From Claude Code" (mockup `d-subagent-detail`). */
        val from: String? = null,
        /** The chat's last prompt on a writable, idle chat: its menu offers "Retry from here". */
        val retryOffered: Boolean = false,
        /** Sent from this phone and not echoed by the host yet; the echo has the same [key]. */
        val pending: Boolean = false,
        /** Drawn above the bubble, in the order they were sent. */
        val attachments: List<SentAttachment> = emptyList(),
    ) : TranscriptRow

    /**
     * An assistant reply. [markdown] is the raw reply text; [streaming] is true only for the live
     * tail (`message.streaming && isLast`). [turnTail] is the last reply of its turn: only a settled
     * turn tail gets the action row and the long-press sheet. [turnText] is what Copy copies (every
     * reply of the turn). [lastReply] is the last reply in the thread, whose action row stays visible.
     */
    @Immutable
    data class Assistant(
        override val key: String,
        val messageId: String,
        val markdown: String,
        val streaming: Boolean = false,
        val turnTail: Boolean = true,
        val lastReply: Boolean = false,
        val retryOffered: Boolean = false,
        val turnText: String = markdown,
        /** Names the message for its cards, the same live and after the chat was loaded again. */
        val cardId: String = messageId,
        /** Its words stand among the steps of a turn, where nothing can select them. */
        val amongSteps: Boolean = false,
        /** What the agent sent beside its words, drawn under them. */
        val attachments: List<SentAttachment> = emptyList(),
    ) : TranscriptRow

    /** Agent handoff divider (`AgentSwitchSeparator.tsx`). Null names use the web fallbacks. */
    @Immutable
    data class AgentSwitch(
        override val key: String,
        val fromName: String?,
        val toName: String?,
        val summary: String? = null,
    ) : TranscriptRow

    /** The "Agent reloaded" divider (`ChatMessageList.tsx:378-386`). */
    @Immutable
    data class AgentReloaded(override val key: String) : TranscriptRow

    /**
     * A row of the turn's work (tool calls, thinking, plans, sub-agents). Drawn by the agent-work
     * unit through the screen's `agentWork` slot; this unit only places it in the list. [reply] is
     * all that the agent said in a turn that ended without an answer: the last such turn of the thread
     * has the icons of an answer under its last line, while it is that turn's [Assistant.lastReply].
     */
    @Immutable
    data class AgentWork(
        override val key: String,
        val work: AgentWorkItem,
        val reply: Assistant? = null,
    ) : TranscriptRow
}

/** This row with no icons under it; a long press still opens its menu. */
fun TranscriptRow.withoutIcons(): TranscriptRow = when (this) {
    is TranscriptRow.Assistant -> copy(lastReply = false)
    is TranscriptRow.AgentWork -> copy(reply = reply?.copy(lastReply = false))
    else -> this
}

/** This row, offering to send the last prompt again or not. */
fun TranscriptRow.withRetry(offered: Boolean): TranscriptRow = when (this) {
    is TranscriptRow.User -> if (retryOffered == offered) this else copy(retryOffered = offered)
    is TranscriptRow.Assistant -> if (retryOffered == offered) this else copy(retryOffered = offered)
    is TranscriptRow.AgentWork -> if (reply == null || reply.retryOffered == offered) this else copy(reply = reply.copy(retryOffered = offered))
    else -> this
}

/**
 * The payload of a [TranscriptRow.AgentWork]. The agent-work unit defines the concrete kinds
 * (`activity`, `tool`, `thought-group`, `worktree` in `ChatMessageList.tsx:340-393`).
 */
@Immutable
interface AgentWorkItem {
    /** Height estimate for the first layout, as the web virtualiser uses (44 for work rows). */
    val estimatedHeightDp: Int get() = 44
}

/** What the transcript asks of the app. The screen never touches the network or the clipboard. */
sealed interface TranscriptEvent {
    /** Copy [text] to the clipboard. The screen shows its own "Copied" tick. */
    data class Copy(val text: String) : TranscriptEvent

    /** Put message [messageId] back in the composer: its [text], and the attachments it was sent with. */
    data class Edit(val messageId: String, val text: String) : TranscriptEvent

    /** Re-run the latest user turn. */
    data class Retry(val messageId: String) : TranscriptEvent

    /** Save a message (or the part of it in select mode) to the chat's notes. */
    data class SaveToNotes(val messageId: String, val text: String) : TranscriptEvent

    /** Fetch the next older page (`loadOlderMessages(sessionId, 50)`). Also the "Try again" tap. */
    data object LoadOlder : TranscriptEvent

    /** The reader came back to the live edge: the retained backfill can be trimmed. */
    data object ReachedLiveEdge : TranscriptEvent

    /** The reader confirmed "Open this link?". */
    data class OpenExternalLink(val url: String) : TranscriptEvent

    /** A file-path link was tapped: open it in the editor. */
    data class OpenFilePath(val path: String, val line: Int?) : TranscriptEvent

    /** The lightbox's Save: keep [item] in the device's Pictures or Movies. */
    data class SaveMedia(val item: ReplyMediaItem) : TranscriptEvent

    /** The lightbox's Share: hand [item]'s file to the system share sheet. */
    data class ShareMedia(val item: ReplyMediaItem) : TranscriptEvent

    /** Hand [text] to the system share sheet. */
    data class Share(val text: String) : TranscriptEvent

    data object RetryRestore : TranscriptEvent

    /** A new chat, Home's composer seeded with [draft] when set (the error screen's secondary). */
    data class NewChat(val draft: String?) : TranscriptEvent

    /** Leave the chat for the chat list ("Back to chats"). */
    data object CloseChat : TranscriptEvent
}
