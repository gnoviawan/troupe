package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.data.domain.PromptBlocks
import dev.usetroupe.android.core.model.ContentBlock

/** Why the transcript of a mentioned chat is not whole in a send (`TRANSCRIPT_GAP_NOTES`, `lib/conversation-envelope.ts`). */
enum class ChatGap(internal val note: String) {
    Unavailable(", transcript unavailable"),
    Omitted(", transcript omitted: context limit"),
    Partial(", transcript partial: earlier history unavailable"),
}

/** One mentioned chat as the agent reads it. [body] is the transcript; [partial] when an earlier part could not be read. */
data class MentionedChat(val title: String, val body: String, val partial: Boolean = false)

/** What the chats of a prompt came to: a text block for each one that fits, and why the others are not whole. */
data class ChatContexts(val blocks: List<ContentBlock.Text>, val gaps: Map<String, ChatGap>)

/** `conversationWireLabel` (`lib/conversation-envelope.ts`): what the agent reads in place of the pill. */
internal fun chatWireLabel(chat: PromptToken.Conversation, gap: ChatGap?): String =
    "(conversation: ${chat.title}${gap?.note.orEmpty()} [termul-chat:${chat.sessionId}])"

/** `conversationEnvelope` (`lib/conversation-envelope.ts`). */
internal fun chatEnvelope(id: String, title: String, body: String): String =
    "<termul-conversation id=\"${escapeAttribute(id)}\" title=\"${escapeAttribute(title)}\">\n" +
        "${body.replace(CLOSE_TAG, "<\\/termul-conversation>")}\n$CLOSE_TAG"

private const val CLOSE_TAG = "</termul-conversation>"

private fun escapeAttribute(value: String): String = buildString {
    for (c in value) when (c) {
        '&' -> append("&amp;")
        '"' -> append("&quot;")
        '<' -> append("&lt;")
        '>' -> append("&gt;")
        else -> append(c)
    }
}

/** The transcript characters one send carries over all of its chats (`CONVERSATION_CONTEXT_CHARS`, `lib/conversation-transcript.ts`). */
const val CHAT_CONTEXT_CHARS: Int = 30_000

/**
 * [chats] read one after the other into a send (`resolveConversationContexts`,
 * `lib/conversation-transcript.ts`). [read] answers null for a chat with nothing to read. Once one
 * does not fit, the later ones are not read at all.
 */
suspend fun chatContexts(chats: List<PromptToken.Conversation>, read: suspend (PromptToken.Conversation) -> MentionedChat?): ChatContexts {
    val blocks = ArrayList<ContentBlock.Text>()
    val gaps = LinkedHashMap<String, ChatGap>()
    var used = 0
    var full = false
    for (chat in chats) {
        val said = if (full) null else read(chat)
        val text = said?.let { chatEnvelope(chat.sessionId, it.title, it.body) }
        if (text != null && used + text.length > CHAT_CONTEXT_CHARS) full = true
        when {
            full -> gaps[chat.sessionId] = ChatGap.Omitted
            text == null -> gaps[chat.sessionId] = ChatGap.Unavailable
            else -> {
                if (said?.partial == true) gaps[chat.sessionId] = ChatGap.Partial
                used += text.length
                blocks += ContentBlock.Text(text)
            }
        }
    }
    return ChatContexts(blocks, gaps)
}

/** The chats this prompt names without their transcript, once each. A prompt is made without them, because reading takes the computer. */
val OutgoingPrompt.chatsToRead: List<PromptToken.Conversation>
    get() {
        val blocks = blocks ?: return emptyList()
        val wire = blocks.wire.firstText() ?: return emptyList()
        return promptTokens((blocks.display ?: return emptyList()).promptText())
            .filterIsInstance<PromptToken.Conversation>()
            .distinctBy { it.sessionId }
            .filter { chatWireLabel(it, ChatGap.Unavailable) in wire }
    }

/** This prompt with [contexts] of its [chatsToRead]: each label says what came of its chat, and the transcripts go last, as on the desktop. */
fun OutgoingPrompt.withChats(contexts: ChatContexts): OutgoingPrompt {
    val blocks = blocks ?: return this
    val chats = chatsToRead
    val wire = blocks.wire.map { block ->
        if (block !is ContentBlock.Text) return@map block
        ContentBlock.Text(
            chats.fold(block.text) { text, chat ->
                text.replace(chatWireLabel(chat, ChatGap.Unavailable), chatWireLabel(chat, contexts.gaps[chat.sessionId]))
            },
        )
    }
    return copy(blocks = PromptBlocks(wire + contexts.blocks, blocks.display))
}

private fun List<ContentBlock>.firstText(): String? = firstNotNullOfOrNull { (it as? ContentBlock.Text)?.text }
