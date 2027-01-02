package dev.usetroupe.android.feature.chat.transcript.markdown

import org.junit.Assert.assertEquals
import org.junit.Test

class PicturesInTextTest {
    private fun inlines(markdown: String) = (parseMarkdown(markdown).single() as MdParagraph).inlines

    /** "words" for a run of text, "[a b]" for a run of pictures. */
    private fun parts(markdown: String): List<String>? = partsAtPictures(inlines(markdown))?.map { part ->
        when (part) {
            is TextPart.Words -> part.inlines.plainText()
            is TextPart.Pictures -> part.images.joinToString(" ", "[", "]") { it.alt }
        }
    }

    @Test
    fun `pictures stand between the words`() {
        assertEquals(null, parts("Only words"))
        assertEquals(listOf("Here it is:", "[a]"), parts("Here it is: ![a](a.png)"))
        assertEquals(listOf("Before", "[a]", "and after", "[b]", "it."), parts("Before ![a](a.png) and after ![b](b.png) it."))
        assertEquals(listOf("[a b c]"), parts("![a](a.png)\n![b](b.png) → ![c](c.png)."))
    }

    @Test
    fun `a link to a picture shows it once under the text`() {
        val under = picturesUnder(inlines("See [plan](docs/plan.png), **[plan](docs/plan.png)**, [notes](notes.md) and [run](run.mp4)."))
        assertEquals(listOf(MdImage("plan", "docs/plan.png"), MdImage("run", "run.mp4")), under)
    }

    @Test
    fun `a path that is only named shows nothing`() {
        assertEquals(emptyList<MdImage>(), picturesUnder(inlines("Saved to docs/plan.png and `docs/b.png`")))
    }

    @Test
    fun `a picture inside a link shows under it`() {
        assertEquals(listOf(MdImage("a", "a.png")), picturesUnder(inlines("[![a](a.png)](https://example.test)")))
    }
}
