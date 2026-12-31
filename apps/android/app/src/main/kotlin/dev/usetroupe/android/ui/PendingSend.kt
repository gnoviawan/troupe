package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.editableAttachments
import dev.usetroupe.android.core.data.composer.sentAttachments
import dev.usetroupe.android.core.data.domain.CONFIG_NAMESPACE_PREFIX
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.RefusedPick
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.platform.randomUuid
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import kotlin.text.unicode.ExperimentalUnicodeApi
import kotlin.text.unicode.codePointCount
import kotlin.text.unicode.offsetByCodePoints

/**
 * A message the user sent that the host has not echoed yet. The phone mints [turnId] at the tap and
 * the host echoes the prompt under it, so [key] is the key the echoed message will have: the
 * transcript shows this until a message with that key arrives, and then it is the same row.
 */
data class PendingSend(
    val turnId: TurnId,
    /** What the bubble says, as the echo will say it. */
    val text: String,
    /** What goes back into the composer when the message does not go out. */
    val restore: ComposerDraft,
    val stage: Stage,
    /** What it carries, as the echo will show it. */
    val attachments: List<SentAttachment> = emptyList(),
) {
    val key: String get() = "turn:${turnId.value}"

    sealed interface Stage {
        /** No agent has the message yet: [agent] is starting for it. */
        data class Starting(val agent: TranscriptAgent?) : Stage

        /** The chats it names are being read for it. */
        data object Reading : Stage

        /** On its way to the agent since [atMs]. */
        data class Sent(val atMs: Long) : Stage
    }

    fun sentAt(atMs: Long): PendingSend = copy(stage = Stage.Sent(atMs))

    companion object {
        fun newTurn(): TurnId = TurnId(randomUuid())
    }
}

/**
 * A new chat from Send until the host has created it. The host mints the chat's id, so until then
 * the chat shows under [id], drawn from [chat] and [controls]: what the launcher knew at the tap.
 */
data class ChatStart(
    val send: PendingSend,
    val chat: ChatSummary,
    val controls: SessionControls,
    /** The computer it starts on. */
    val hostId: String,
    /** The host's chat, once there is one. */
    val startedAs: SessionId? = null,
    /** What it was sent with that its agent did not take. */
    val refused: RefusedPick? = null,
) {
    val id: String get() = chat.id.value

    /** Where the words typed in it wait until it has started. */
    val draftKey: DraftKey.Start get() = DraftKey.Start(hostId, id, chat.projectId?.value)

    /** Where its message is until the computer has the chat. Not [draftKey], which the chat's own field shows. */
    val sentKey: DraftKey.Start get() = draftKey.copy(startId = "$id#sent")

    companion object {
        private const val PREFIX = "new:"
        private const val MAX_TITLE = 48

        fun of(send: PendingSend, project: Project?, entry: ComposerAgentEntry, controls: SessionControls, hostId: String, nowMs: Long) = ChatStart(
            send = send,
            chat = ChatSummary(
                id = SessionId(PREFIX + send.turnId.value),
                projectId = project?.id,
                title = titleFrom(send.text),
                createdAt = nowMs,
                updatedAt = nowMs,
                cwd = project?.path.orEmpty(),
                status = PersistedSessionStatus.Active,
                quick = project == null,
                stableAgentNamespace = CONFIG_NAMESPACE_PREFIX + entry.configId,
            ),
            controls = controls,
            hostId = hostId,
        )

        /** The name the host will give the chat: its first prompt's first line, cut short (`normalize_title`, `normalize.rs`). */
        @OptIn(ExperimentalUnicodeApi::class)
        private fun titleFrom(text: String): String {
            val line = text.lineSequence().firstOrNull { it.isNotBlank() }.orEmpty().trim()
            return if (line.codePointCount(0, line.length) > MAX_TITLE) line.take(line.offsetByCodePoints(0, MAX_TITLE)) + "…" else line
        }

        /** [chatId] stands for a chat the host has not created yet. */
        fun isStart(chatId: String): Boolean = chatId.startsWith(PREFIX)
    }
}

private const val KEPT_STARTS = 8

/** [start] has its chat. The last ones before it stay as well: when several end at the same time, each still has to be taken over. */
fun Map<String, ChatStart>.finished(start: ChatStart): Map<String, ChatStart> =
    this - filterValues { it.startedAs != null }.keys.toList().dropLast(KEPT_STARTS - 1) + (start.id to start)

/** The start that [chatId] is, or came from. */
fun Map<String, ChatStart>.startOf(chatId: String): ChatStart? = this[chatId] ?: values.firstOrNull { it.startedAs?.value == chatId }

/** The prompt as a message on its way in [stage]; [restore] is the draft it came from. */
fun OutgoingPrompt.pending(turnId: TurnId, restore: ComposerDraft, stage: PendingSend.Stage): PendingSend =
    bubble.let { PendingSend(turnId, it.text, restore, stage, sentAttachments(it.blocks)) }

/** This draft back in the composer, ahead of what was [typed] there since it was sent. */
fun ComposerDraft.backBefore(typed: ComposerDraft): ComposerDraft =
    if (typed.isBlank) this else appendBlock(typed).copy(attachments = attachments + typed.attachments, meant = meant || typed.meant)

/** This draft with what [prompt] carried besides its words, so an edit or a refused retry loses nothing. */
fun ComposerDraft.with(prompt: TranscriptItem.UserMessage): ComposerDraft =
    copy(attachments = editableAttachments(prompt.key, prompt.blocks), skillPaths = prompt.skillPaths)

/** A queued prompt back in the composer. */
fun QueuedPrompt.draft(): ComposerDraft =
    ComposerDraft.fromDisplay(displayText).copy(attachments = editableAttachments(id, shown))
