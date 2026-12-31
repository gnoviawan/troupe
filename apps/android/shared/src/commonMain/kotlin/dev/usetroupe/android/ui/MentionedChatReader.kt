package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.MentionedChat
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.composer.chatContexts
import dev.usetroupe.android.core.data.composer.chatsToRead
import dev.usetroupe.android.core.data.composer.withChats
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.feature.chat.work.Handoff
import dev.usetroupe.android.feature.chat.work.HandoffMessage
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** `TRANSCRIPT_TAIL_LIMIT` (`lib/conversation-transcript.ts`). */
private const val TAIL = 200

/** A message does not wait longer than this for one chat it names; the agent is told that the transcript is missing. */
internal const val MENTION_READ_MS = 8_000L

/** [prompt] with what was said in the chats it names, read from the computer now. */
internal suspend fun HostWorkspace.withMentionedChats(prompt: OutgoingPrompt, compute: CoroutineDispatcher = Dispatchers.Default): OutgoingPrompt {
    val chats = prompt.chatsToRead
    if (chats.isEmpty()) return prompt
    return prompt.withChats(chatContexts(chats) { withTimeoutOrNull(MENTION_READ_MS) { read(it, compute) } })
}

/**
 * [chat] as the agent reads it (`readConversationTranscript`). A chat that switched agents is several
 * sessions for the computer, each counting its events from 1, so each one's go after those before it.
 */
private suspend fun HostWorkspace.read(chat: PromptToken.Conversation, compute: CoroutineDispatcher): MentionedChat? {
    val row = chats.value.firstOrNull { row -> row.id.value == chat.sessionId || row.chainIds.any { it.value == chat.sessionId } }
    val sessions = row?.chainIds?.ifEmpty { null } ?: listOf(SessionId(chat.sessionId))
    val parts = coroutineScope { sessions.map { async { chatTail(it, TAIL) } }.awaitAll() }
    if (parts.all { it == null }) return null
    val agent = agentEntries.value.firstOrNull { it.configId == row?.agentConfigId }?.name
    return withContext(compute) {
        val messages = ArrayList<HandoffMessage>()
        val calls = ArrayList<WorkToolCall>()
        var before = 0L
        for (part in parts.filterNotNull()) {
            messages += WorkMapping.messages(part).map { HandoffMessage(it.role, it.blocks, it.timestamp, before + (it.seq ?: 0), it.streaming) }
            calls += WorkMapping.toolCalls(part).map { it.copy(seq = before + (it.seq ?: 0)) }
            before += part.newestSeq
        }
        val title = Handoff.contextLine(chat.title)
        MentionedChat(title, Handoff.chatContext(title, messages, calls, agent), partial = parts.any { it == null })
    }
}

private val TranscriptModel.newestSeq: Long get() = maxOf(lastSeq, items.maxOfOrNull { it.seq } ?: 0, 1)
