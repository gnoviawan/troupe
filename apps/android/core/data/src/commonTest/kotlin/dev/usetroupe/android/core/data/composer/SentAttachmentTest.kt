package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.model.ContentBlock
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** What a sent message shows besides its text, as `chat-media-source.ts` reads the same blocks. */
class SentAttachmentTest {
    private val photo = ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")

    private fun link(uri: String, name: String, mimeType: String? = null) = ContentBlock.ResourceLink(uri = uri, name = name, mimeType = mimeType)

    private fun resource(vararg fields: Pair<String, String>) =
        ContentBlock.Resource(buildJsonObject { fields.forEach { (key, value) -> put(key, value) } })

    private fun ready(result: ComposeResult): OutgoingPrompt = (result as ComposeResult.Ready).prompt

    @Test
    fun `a photo is an image and text is no attachment`() {
        assertEquals(
            listOf(SentAttachment.Image("Image", SentMedia.bytes("image/jpeg", "aGk="))),
            sentAttachments(listOf(ContentBlock.Text("look"), photo)),
        )
        assertEquals(emptyList(), sentAttachments(listOf(ContentBlock.Text("look"))))
    }

    @Test
    fun `media is told by mime type then by the address then by the name`() {
        val url = SentMedia.url("https://example.test/a.PNG?x=1")
        assertEquals(
            listOf(
                SentAttachment.Image("shot", url),
                SentAttachment.Video("clip.webm", SentMedia.url("https://example.test/clip.webm")),
                SentAttachment.Image("b.gif", SentMedia.bytes("image/gif", "AAAA")),
                SentAttachment.Audio("audio", SentMedia.bytes("audio/wav", "BBBB")),
            ),
            sentAttachments(
                listOf(
                    link("https://example.test/a.PNG?x=1", "shot"),
                    link("https://example.test/clip.webm", ""),
                    resource("uri" to "file:///tmp/b.gif", "mimeType" to "image/gif", "blob" to "AAAA"),
                    ContentBlock.Audio(data = "BBBB", mimeType = "audio/wav"),
                ),
            ),
        )
    }

    @Test
    fun `a file on the computer is a card with its name and type`() {
        assertEquals(
            listOf(
                SentAttachment.File("q3 report.pdf", "application/pdf"),
                SentAttachment.File("talk.mp3", null),
            ),
            sentAttachments(
                listOf(link("file:///w/q3%20report.pdf", "", "application/pdf"), link("https://example.test/talk.mp3", "talk.mp3")),
            ),
        )
    }

    @Test
    fun `a picture or video on the computer keeps its address`() {
        val (shot, clip) = sentAttachments(listOf(link("file:///w/my%20shot.png", "shot.png"), link("file:///w/run.mp4", "")))
        assertEquals(SentAttachment.Image("shot.png", SentMedia.url("file:///w/my%20shot.png")), shot)
        assertEquals("file:///w/run.mp4", (clip as SentAttachment.Video).media.address)
        assertEquals(null, SentMedia.bytes("image/png", "aGk=").address)
    }

    @Test
    fun `embedded text is named after its file and cut where the bubble stops`() {
        val short = resource("uri" to "attachment:///console%20log.txt", "mimeType" to "text/plain", "text" to "boom")
        assertEquals(listOf(SentAttachment.TextFile("console log.txt", "boom")), sentAttachments(listOf(short)))
        val long = sentAttachments(listOf(resource("uri" to "attachment:///a.log", "text" to "x".repeat(MAX_SHOWN_TEXT + 1)))).single()
        assertEquals("x".repeat(MAX_SHOWN_TEXT) + "\n…", (long as SentAttachment.TextFile).text)
    }

    @Test
    fun `a project file shown as a pill is not a card too`() {
        val pill = PromptToken.File("auth.ts", "C:\\w\\auth.ts").raw
        val linked = link("file:///C:/w/auth.ts", "auth.ts")
        val other = link("file:///C:/w/notes.md", "notes.md")
        assertEquals(listOf("notes.md"), sentAttachments(listOf(ContentBlock.Text("fix $pill"), linked, other)).map { it.name })
        assertEquals(listOf("auth.ts"), sentAttachments(listOf(ContentBlock.Text("fix it"), linked)).map { it.name })
    }

    @Test
    fun `a picture is compared and printed without its bytes`() {
        val bytes = "QUJD".repeat(100)
        val media = SentMedia.bytes("image/png", bytes)
        assertEquals(media, SentMedia.bytes("image/png", bytes.toCharArray().concatToString()))
        assertNotEquals(media, SentMedia.bytes("image/png", "QUJE".repeat(100)))
        assertNotEquals(media, SentMedia.bytes("image/jpeg", bytes))
        assertEquals("data:image/png;base64,$bytes", media.url)
        assertFalse("QUJD" in SentAttachment.Image("Image", media).toString())
    }

    @Test
    fun `the message before the echo is the one the echo makes`() {
        val skill = PromptToken.Skill("bmad-build").raw
        val file = PromptToken.File("login.ts", "/w/login.ts").raw
        val picked = listOf(PendingAttachment.Image("a1", "beach.jpg", "image/jpeg", "aGk="), PendingAttachment.TextFile("a2", "a.log", "text/plain", "boom"))
        listOf("what is this", "", "use $skill on $file").forEach { typed ->
            val prompt = ready(composePrompt(typed, picked, mapOf("bmad-build" to "/s/SKILL.md")))
            val echo = wireBlocksToDisplay(prompt.blocks!!.let { it.display ?: it.wire })
            assertEquals(echo, prompt.bubble)
            assertEquals(listOf("Image", "a.log"), sentAttachments(prompt.bubble.blocks).map { it.name })
        }
        assertEquals("just words", ready(composePrompt("just words")).bubble.text)
    }

    @Test
    fun `an edit sends the same attachments again`() {
        val text = "x".repeat(MAX_SHOWN_TEXT + 10)
        val log = resource("uri" to "attachment:///a.log", "mimeType" to "text/plain", "text" to text)
        val pdf = link("file:///w/report.pdf", "report.pdf", "application/pdf")
        val blocks = listOf(ContentBlock.Text("look"), photo, log, pdf)
        val again = editableAttachments("turn:t1", blocks)
        assertEquals(3, again.map { it.id }.toSet().size)
        assertEquals(blocks, ready(composePrompt("look", again)).blocks!!.wire)
        assertEquals(sentAttachments(blocks).map { it.name }, again.map { it.sent().name })
    }

    @Test
    fun `an edit keeps the address and the notes another app gave a file`() {
        val meta = buildJsonObject { put("origin", "desktop") }
        val log = ContentBlock.Resource(
            buildJsonObject {
                put("uri", "file:///w/a.log")
                put("mimeType", "text/plain")
                put("text", "boom")
            },
            meta = meta,
        )
        val shot = ContentBlock.Image(data = "aGk=", mimeType = "image/png", uri = "file:///w/shot.png", annotations = meta)
        val blocks = listOf(ContentBlock.Text("look"), log, shot)
        val again = editableAttachments("turn:t1", blocks)
        assertEquals(blocks, ready(composePrompt("look", again)).blocks!!.wire)
        assertEquals(sentAttachments(blocks), again.map { it.sent() })
    }

    @Test
    fun `a photo stored as a data address shows in the composer as it does in the message`() {
        val blocks = listOf(ContentBlock.Image(data = "data:image/png;base64,aGk=", mimeType = "image/png"))
        val again = editableAttachments("turn:t1", blocks)
        assertEquals("data:image/png;base64,aGk=", (again.single().sent() as SentAttachment.Image).media.url)
        assertEquals(sentAttachments(blocks), again.map { it.sent() })
        assertEquals(blocks, ready(composePrompt("", again)).blocks!!.wire)
    }

    @Test
    fun `a message without words is named after what it carries`() {
        val image = SentAttachment.Image("Image", SentMedia.bytes("image/png", "AA"))
        val file = SentAttachment.File("a.pdf", null)
        assertEquals("", attachmentSummary(emptyList()))
        assertEquals("Photo", attachmentSummary(listOf(image)))
        assertEquals("2 photos", attachmentSummary(listOf(image, image)))
        assertEquals("a.pdf", attachmentSummary(listOf(file)))
        assertEquals("2 attachments", attachmentSummary(listOf(image, file)))
        assertTrue(sentAttachments(listOf(ContentBlock.Unknown(buildJsonObject { put("type", "future") }))).single() is SentAttachment.File)
    }
}
