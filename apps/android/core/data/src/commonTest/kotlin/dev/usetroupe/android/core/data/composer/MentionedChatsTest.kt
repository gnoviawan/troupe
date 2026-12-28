package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.model.ContentBlock
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals

/** A chat named in a prompt: what the bubble keeps and what the agent gets, against the desktop's own texts. */
class MentionedChatsTest {
    private val login = ChatMention("s-1", "Fix the login", "troupe-web").token
    private val docs = ChatMention("s-2", "Docs", "Quick chat").token

    private fun prompt(display: String, attachments: List<PendingAttachment> = emptyList()) =
        (composePrompt(display, attachments) as ComposeResult.Ready).prompt

    private fun OutgoingPrompt.wire(): List<String> = blocks!!.wire.map { (it as ContentBlock.Text).text }

    @Test
    fun `the transcript goes behind the words and the bubble keeps the pill`() = runTest {
        val prompt = prompt("Go on from ${login.raw} please")
        assertEquals(listOf(login), prompt.chatsToRead)
        assertEquals(listOf("Go on from (conversation: Fix the login, transcript unavailable [termul-chat:s-1]) please"), prompt.wire())

        val sent = prompt.withChats(chatContexts(prompt.chatsToRead) { MentionedChat("Fix the login", "User: hi") })
        assertEquals(
            listOf(
                "Go on from (conversation: Fix the login [termul-chat:s-1]) please",
                "<termul-conversation id=\"s-1\" title=\"Fix the login\">\nUser: hi\n</termul-conversation>",
            ),
            sent.wire(),
        )
        assertEquals(prompt.bubble, sent.bubble)
        assertEquals(prompt.text, sent.text)
        assertEquals(emptyList(), sent.chatsToRead, "it is not read a second time")
    }

    @Test
    fun `the label says why a transcript is not whole`() = runTest {
        val prompt = prompt("${login.raw} ${docs.raw}")
        val sent = prompt.withChats(chatContexts(prompt.chatsToRead) { if (it == login) null else MentionedChat("Docs", "x", partial = true) })
        assertEquals(
            "(conversation: Fix the login, transcript unavailable [termul-chat:s-1]) " +
                "(conversation: Docs, transcript partial: earlier history unavailable [termul-chat:s-2])",
            sent.wire().first(),
        )
        assertEquals(2, sent.wire().size)
    }

    @Test
    fun `after the first chat that does not fit the later ones are not read`() = runTest {
        val read = ArrayList<String>()
        val chats = listOf("a", "b", "c").map { ChatMention(it, it, "").token }
        val contexts = chatContexts(chats) {
            read += it.sessionId
            MentionedChat(it.title, "x".repeat(if (it.sessionId == "a") 20_000 else 12_000))
        }
        assertEquals(listOf("a", "b"), read)
        assertEquals(1, contexts.blocks.size)
        assertEquals(mapOf("b" to ChatGap.Omitted, "c" to ChatGap.Omitted), contexts.gaps)
    }

    @Test
    fun `a photo goes between the words and the transcript, and one chat named twice is read once`() = runTest {
        val photo = PendingAttachment.Image("i1", "shot.jpg", "image/jpeg", "aGk=")
        val prompt = prompt("${login.raw} and ${login.raw}", listOf(photo))
        assertEquals(listOf(login), prompt.chatsToRead)
        val wire = prompt.withChats(chatContexts(prompt.chatsToRead) { MentionedChat("Fix the login", "hi") }).blocks!!.wire
        assertEquals(listOf("Text", "Image", "Text"), wire.map { it::class.simpleName })
        assertEquals(ContentBlock.Text("(conversation: Fix the login [termul-chat:s-1]) and (conversation: Fix the login [termul-chat:s-1])"), wire.first())
    }

    @Test
    fun `a title cannot end its pill or the block around the transcript`() {
        assertEquals("Untitled chat", ChatMention("s", " \uE00B\u001F ", "").token.title)
        assertEquals("two lines", ChatMention("s", "two\n lines", "").token.title)
        assertEquals(
            "<termul-conversation id=\"s\" title=\"&lt;a&gt; &amp; &quot;b&quot;\">\nsay <\\/termul-conversation>\n</termul-conversation>",
            chatEnvelope("s", "<a> & \"b\"", "say </termul-conversation>"),
        )
    }

    @Test
    fun `a prompt without a chat has none to read`() {
        assertEquals(emptyList(), prompt("hello").chatsToRead)
        assertEquals(emptyList(), prompt("Use ${TROUPE_TOOLS.first().token.raw}").chatsToRead)
    }
}
