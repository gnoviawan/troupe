package dev.usetroupe.android.feature.chat.transcript.cards

import android.view.View
import android.view.ViewGroup
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebView
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** An agent's page as part of a chat: when it runs, and what is left of it when it ends. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w360dp-h800dp-xxhdpi")
class PageInChatTest : CardsTestBase() {
    private val card = "```openui\nroot = Card([Text(\"Above\"), HtmlView(\"<button>Hi</button>\", null, \"Loan\"), Text(\"Below\")])\n```"

    private fun webView(): WebView? {
        fun find(view: View): WebView? = when (view) {
            is WebView -> view
            is ViewGroup -> (0 until view.childCount).firstNotNullOfOrNull { find(view.getChildAt(it)) }
            else -> null
        }
        return find((rule.onRoot().fetchSemanticsNode().root as ViewRootForTest).view)
    }

    private fun WebView.stops() = rule.runOnUiThread {
        shadowOf(this).webViewClient.onRenderProcessGone(this, object : RenderProcessGoneDetail() {
            override fun didCrash() = true
            override fun rendererPriorityAtExit() = 0
        })
    }

    @Test
    fun `a page that stops is closed and can be opened again`() {
        show(card)
        val first = checkNotNull(webView())
        rule.onRoot().captureRoboImage("build/outputs/roborazzi/cards/page-running.png")
        first.stops()
        rule.onNodeWithText("This page stopped working, so it was closed.").assertIsDisplayed()
        rule.onRoot().captureRoboImage("build/outputs/roborazzi/cards/page-stopped.png")
        assertTrue(shadowOf(first).wasDestroyCalled())
        assertNull(webView())

        rule.onNodeWithText("Open again").performClick()
        rule.waitForIdle()
        assertNotNull(webView())
    }

    @Test
    fun `a page that the reader touched last goes without taking the chat with it`() {
        composer = { BasicTextField("", onValueChange = {}) }
        show(card)
        val page = checkNotNull(webView())
        rule.runOnUiThread {
            // Robolectric's web view never takes the focus itself, a view inside it does.
            val field = View(page.context).apply { isFocusableInTouchMode = true }
            page.addView(field)
            assertTrue(field.requestFocus())
        }
        page.stops()
        rule.waitForIdle()
        rule.onRoot().captureRoboImage("build/outputs/roborazzi/cards/page-stopped-in-focus.png")
        rule.onNodeWithText("Below").assertIsDisplayed()
    }

    @Test
    fun `a page is closed when the reader leaves and a reply that still arrives runs none`() {
        streaming = true
        show(card)
        assertNull(webView())
        rule.onNodeWithText("Preparing the interactive view…").assertIsDisplayed()
        streaming = false
        rule.waitForIdle()
        val page = checkNotNull(webView())
        inChat = false
        rule.waitForIdle()
        assertTrue(shadowOf(page).wasDestroyCalled())
        assertNull(webView())
    }
}
