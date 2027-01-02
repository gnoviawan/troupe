package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * A bare URL in a reply shows in full, wraps with the prose, keeps its globe on the same line as
 * its first characters, and a tap on it opens that exact URL.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class UrlChipTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val url = "https://github.com/gnoviawan/troupe/releases/tag/v0.7.0-nightly-build-315-with-a-long-tag"
    private val markdown = "Release link: $url"

    private fun prose(onLink: (String) -> Unit = {}): ProseString {
        val inlines = (parseMarkdown(markdown).single() as MdParagraph).inlines
        return buildProse(inlines, TroupeColors.Dark, MarkdownActions(onExternalLink = onLink))
    }

    @Test
    fun `the full URL is shown with the globe joined to it`() {
        val text = prose().text.text
        assertTrue("full URL in \"$text\"", text.contains(url))
        assertFalse("no ellipsis in \"$text\"", text.contains('…'))
        assertTrue("globe joined by a narrow no-break space in \"$text\"", text.contains("🌐\u202F$url"))
    }

    @Test
    fun `a tap on the link opens the full URL`() {
        val opened = mutableListOf<String>()
        val text = prose(opened::add).text
        val link = text.getLinkAnnotations(0, text.length).single()
        assertEquals(url, text.text.substring(link.start, link.end))
        val clickable = link.item as LinkAnnotation.Clickable
        clickable.linkInteractionListener!!.onClick(clickable)
        assertEquals(listOf(url), opened)
    }

    @Test
    fun `a long URL wraps with its globe on its first line`() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                AgentProse(markdown, streaming = false, modifier = Modifier.width(240.dp))
            }
        }
        val node = composeRule.onNode(hasText(url, substring = true)).fetchSemanticsNode()
        val layouts = mutableListOf<TextLayoutResult>()
        node.config.getOrNull(SemanticsActions.GetTextLayoutResult)!!.action!!.invoke(layouts)
        val layout = layouts.single()
        val shown = layout.layoutInput.text.text
        val urlStart = shown.indexOf(url)
        val globe = shown.indexOf("🌐")
        assertTrue("URL in the laid out text", urlStart >= 0 && globe >= 0)
        assertEquals("globe and URL start share a line", layout.getLineForOffset(globe), layout.getLineForOffset(urlStart))
        assertTrue("the URL wraps", layout.getLineForOffset(urlStart + url.length - 1) > layout.getLineForOffset(urlStart))
        assertFalse("nothing is clipped", layout.hasVisualOverflow)
    }
}
