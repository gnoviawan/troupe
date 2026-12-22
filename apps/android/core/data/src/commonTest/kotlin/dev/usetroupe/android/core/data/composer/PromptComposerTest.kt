package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.model.ContentBlock
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** What a draft sends, block for block, against `composer-send-blocks.ts` `buildComposerSend`. */
class PromptComposerTest {
    private val image = PendingAttachment.Image("i1", "shot.jpg", "image/jpeg", "aGk=")
    private val notes = PendingAttachment.TextFile("t1", "my notes.md", "text/markdown", "# todo")
    private val login = FileMention("src/login.ts", "/w/app/src/login.ts")
    private val build = SkillRef("bmad-build", "/home/me/.agents/skills/bmad-build/SKILL.md")

    @Test
    fun `plain text sends as text with no blocks`() {
        val prompt = composePrompt(PromptDraft("  fix the test  "))
        assertEquals(OutgoingPrompt("fix the test"), prompt)
        assertTrue(prompt!!.textOnly)
    }

    @Test
    fun `an empty draft sends nothing`() {
        assertNull(composePrompt(PromptDraft("   ")))
    }

    @Test
    fun `attachments follow the text block and need no display copy`() {
        val prompt = composePrompt(PromptDraft("what is this", attachments = listOf(image, notes)))!!
        val expected = listOf(
            ContentBlock.Text("what is this"),
            ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg"),
            ContentBlock.Resource(
                buildJsonObject {
                    put("uri", "attachment:///my%20notes.md")
                    put("mimeType", "text/markdown")
                    put("text", "# todo")
                },
            ),
        )
        assertEquals(expected, prompt.blocks?.wire)
        assertNull(prompt.blocks?.display)
        assertFalse(prompt.textOnly)
    }

    @Test
    fun `an image alone sends without a text block`() {
        val prompt = composePrompt(PromptDraft("", attachments = listOf(image)))!!
        assertEquals(listOf<ContentBlock>(ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")), prompt.blocks?.wire)
        assertEquals("", prompt.text)
    }

    @Test
    fun `a mention reads as its display in parentheses on the wire with one resource_link and keeps the typed text for display`() {
        val prompt = composePrompt(PromptDraft("look at @src/login.ts, and @src/login.ts again", mentions = listOf(login, login)))!!
        assertEquals(
            listOf(
                ContentBlock.Text("look at (src/login.ts), and (src/login.ts) again"),
                ContentBlock.ResourceLink(uri = "file:///w/app/src/login.ts", name = "src/login.ts", mimeType = "text/typescript"),
            ),
            prompt.blocks?.wire,
        )
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("look at @src/login.ts, and @src/login.ts again")), prompt.blocks?.display)
        assertEquals("look at @src/login.ts, and @src/login.ts again", prompt.text)
    }

    @Test
    fun `a mention the user deleted from the text is dropped`() {
        assertEquals(OutgoingPrompt("just text"), composePrompt(PromptDraft("just text", mentions = listOf(login))))
        // A longer word that starts with the token is not the mention.
        assertEquals(OutgoingPrompt("@src/login.tsx"), composePrompt(PromptDraft("@src/login.tsx", mentions = listOf(login))))
    }

    @Test
    fun `a folder mention reads as its bare path on the wire and links nothing`() {
        val routes = FileMention("src/routes/", "/w/app/src/routes/")
        val prompt = composePrompt(PromptDraft("tidy @src/routes/ and @src/login.ts", mentions = listOf(routes, login)))!!
        assertEquals(ContentBlock.Text("tidy src/routes/ and (src/login.ts)"), prompt.blocks!!.wire.first())
        assertEquals(listOf("file:///w/app/src/login.ts"), prompt.blocks!!.wire.filterIsInstance<ContentBlock.ResourceLink>().map { it.uri })
    }

    @Test
    fun `resource links to one uri are deduped across mentions`() {
        val twin = FileMention("./src/login.ts", login.absPath)
        val prompt = composePrompt(PromptDraft("@src/login.ts @./src/login.ts", mentions = listOf(login, twin)))!!
        assertEquals(1, prompt.blocks!!.wire.count { it is ContentBlock.ResourceLink })
    }

    @Test
    fun `a skill frames the wire text and the display keeps the typed text`() {
        val prompt = composePrompt(PromptDraft("/bmad-build the login story", skills = listOf(build)))!!
        val framed = "# Agent Skills\n\nbmad-build: /home/me/.agents/skills/bmad-build/SKILL.md\n\n---\n\n(bmad-build) the login story"
        assertEquals(listOf<ContentBlock>(ContentBlock.Text(framed)), prompt.blocks?.wire)
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("/bmad-build the login story")), prompt.blocks?.display)
    }

    @Test
    fun `a skill with no other text sends only the skills section`() {
        val prompt = composePrompt(PromptDraft("/bmad-build", skills = listOf(build)))!!
        assertEquals(
            listOf<ContentBlock>(ContentBlock.Text("# Agent Skills\n\nbmad-build: /home/me/.agents/skills/bmad-build/SKILL.md\n\n---\n\n(bmad-build)")),
            prompt.blocks?.wire,
        )
    }

    @Test
    fun `attachments with a mention go in both the wire and the display`() {
        val prompt = composePrompt(PromptDraft("compare @src/login.ts", listOf(image), listOf(login)))!!
        assertEquals(
            listOf(
                ContentBlock.Text("compare (src/login.ts)"),
                ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg"),
                ContentBlock.ResourceLink(uri = "file:///w/app/src/login.ts", name = "src/login.ts", mimeType = "text/typescript"),
            ),
            prompt.blocks?.wire,
        )
        assertEquals(
            listOf(ContentBlock.Text("compare @src/login.ts"), ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")),
            prompt.blocks?.display,
        )
    }

    @Test
    fun `file urls escape like encodeURI`() {
        assertEquals("file:///w/my%20app/a#b.ts", pathToFileUrl("/w/my app/a#b.ts"))
        assertEquals("file:///C:/src/a.ts", pathToFileUrl("C:\\src\\a.ts"))
        assertEquals("caf%C3%A9.md", encodeUriComponent("café.md"))
    }

    @Test
    fun `text likeness and mime guesses follow the web composer`() {
        assertTrue(isTextLike("Dockerfile", null))
        assertTrue(isTextLike("data.bin", "application/json"))
        assertTrue(isTextLike("a.kt", "application/octet-stream"))
        assertFalse(isTextLike("archive.zip", "application/zip"))
        assertEquals("image/png", guessMimeType("a/b/shot.PNG"))
        assertEquals("text/plain", guessMimeType("unknown.xyz"))
    }
}
