package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.data.domain.PromptBlocks
import dev.usetroupe.android.core.model.ContentBlock
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/**
 * What a draft sends when it has no pill, and what stops a send. `ComposerVectorsTest` (feature/chat)
 * holds every shape with pills to the PWA's own output.
 */
class PromptComposerTest {
    private val image = PendingAttachment.Image("i1", "shot.jpg", "image/jpeg", "aGk=")
    private val build = PromptToken.Skill("bmad-build").raw

    @Test
    fun `an empty draft sends nothing and an image alone sends without a text block`() {
        assertEquals(ComposeResult.Empty, composePrompt("   "))
        val prompt = (composePrompt("", listOf(image)) as ComposeResult.Ready).prompt
        assertEquals(PromptBlocks(listOf(ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg"))), prompt.blocks)
        assertEquals("", prompt.text)
    }

    @Test
    fun `a skill nobody has a path for stops the send and the resend`() {
        assertEquals(ComposeResult.MissingSkill("bmad-build"), composePrompt("$build now"))
        assertEquals(ComposeResult.MissingSkill("bmad-build"), resendPrompt(listOf(ContentBlock.Text("$build now")), emptyMap()))
        assertEquals("Skill 'bmad-build' is missing a path", ComposeResult.MissingSkill("bmad-build").message)
        assertTrue(composePrompt("$build now", skillPaths = mapOf("bmad-build" to "/s/SKILL.md")) is ComposeResult.Ready)
    }

    @Test
    fun `a resend with nothing left in it sends nothing`() {
        assertEquals(ComposeResult.Empty, resendPrompt(emptyList(), emptyMap()))
        assertEquals(ComposeResult.Empty, resendPrompt(listOf(ContentBlock.Text(" ")), emptyMap()))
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
