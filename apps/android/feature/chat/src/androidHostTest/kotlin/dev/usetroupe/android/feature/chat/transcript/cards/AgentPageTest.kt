package dev.usetroupe.android.feature.chat.transcript.cards

import android.net.Uri
import android.view.MotionEvent
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.widget.FrameLayout
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * What the app itself holds an agent's page to. The frame around the page and its script are
 * `card_shell.html` and `card_page.js`, which need a browser: Robolectric's web view runs neither.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class AgentPageTest {
    private val heights = mutableListOf<Float>()
    private var left = 0
    private var gone = 0

    private fun page(html: String = "<p>hi") = AgentPage(
        ApplicationProvider.getApplicationContext(),
        html,
        "A page",
        AgentPageNews(dark = true, data = emptyMap()),
        AgentPageEvents(onHeight = { heights += it }, onLeft = { left++ }, onGone = { gone++ }),
    )

    private fun request(url: String) = object : WebResourceRequest {
        override fun getUrl(): Uri = Uri.parse(url)
        override fun isForMainFrame() = false
        override fun isRedirect() = false
        override fun hasGesture() = true
        override fun getMethod() = "GET"
        override fun getRequestHeaders() = emptyMap<String, String>()
    }

    @Test
    fun `it reaches no file, no provider and no storage`() {
        val settings = page().view.settings
        assertFalse(settings.allowFileAccess)
        assertFalse(settings.allowContentAccess)
        @Suppress("DEPRECATION")
        assertFalse(settings.allowFileAccessFromFileURLs || settings.allowUniversalAccessFromFileURLs)
        assertFalse(settings.domStorageEnabled)
        assertFalse(settings.supportMultipleWindows())
        assertFalse(settings.javaScriptCanOpenWindowsAutomatically)
        assertEquals(WebSettings.MIXED_CONTENT_NEVER_ALLOW, settings.mixedContentMode)
    }

    @Test
    fun `it is as high as its place in the card`() {
        assertEquals(ViewGroup.LayoutParams.MATCH_PARENT, page().view.layoutParams.height)
    }

    @Test
    fun `it has an origin of its own and nothing of the app to call`() {
        val shadow = shadowOf(page().view)
        assertNull("the shell has no address, so its origin is opaque", shadow.lastLoadDataWithBaseURL.baseUrl)
        assertTrue("allow-scripts" in shadow.lastLoadDataWithBaseURL.data)
        assertFalse("allow-same-origin" in shadow.lastLoadDataWithBaseURL.data)
    }

    @Test
    fun `it asks only the script hosts`() {
        for (allowed in listOf("https://cdn.jsdelivr.net/npm/d3", "https://esm.sh/react", "data:image/png;base64,", "blob:null/1")) {
            assertTrue(allowed, agentPageMayLoad(Uri.parse(allowed)))
        }
        val refused = listOf(
            "https://example.com/x.js", "http://cdn.jsdelivr.net/npm/d3", "https://cdn.jsdelivr.net:8443/x", "https://cdn.jsdelivr.net.example.com/x",
            "https://cdn.jsdelivr.net@example.com/x", "file:///data/data/x", "content://contacts", "http://127.0.0.1:8080/",
        )
        val view = page().view
        val guard = shadowOf(view).webViewClient
        for (url in refused) {
            assertEquals(url, 403, guard.shouldInterceptRequest(view, request(url))?.statusCode)
        }
    }

    @Test
    fun `it cannot lead the web view anywhere`() {
        val view = page().view
        val guard = shadowOf(view).webViewClient
        for (url in listOf("https://example.com", "intent://x#Intent;end", "tel:123", "about:blank")) {
            assertTrue(url, guard.shouldOverrideUrlLoading(view, request(url)))
        }
    }

    @Test
    fun `the policy covers all of the agent's markup`() {
        val document = agentDocument("<script>mine()</script>", dark = false, script = "ours()")
        val policy = document.indexOf("Content-Security-Policy")
        assertTrue(policy in 0 until document.indexOf("ours()"))
        assertTrue(document.indexOf("ours()") < document.indexOf("mine()"))
        assertTrue("default-src 'none'" in AgentPagePolicy && "form-action 'none'" in AgentPagePolicy && "frame-src 'none'" in AgentPagePolicy)
    }

    @Test
    fun `nothing it says is trusted`() {
        val page = page()
        val junk = listOf(
            null, "", "nonsense", "[]", "1", """{"card":3}""", """{"card":["height"]}""", """{"card":"height"}""", """{"card":"height","height":"NaN"}""",
            """{"card":"height","height":-4}""", """{"card":"height","height":{"a":1}}""", """{"card":"open","url":"x"}""", """{"card":"left"""" + " ".repeat(500) + "}",
        )
        junk.forEach(page::hear)
        assertTrue(heights.isEmpty() && left == 0)

        page.hear("""{"card":"height","height":420}""")
        page.hear("""{"card":"left"}""")
        assertEquals(listOf(420f), heights)
        assertEquals(1, left)
    }

    @Test
    fun `a closed page says nothing more`() {
        val page = page()
        page.close()
        page.close()
        page.hear("""{"card":"height","height":420}""")
        assertTrue(heights.isEmpty())
        assertTrue(shadowOf(page.view).wasDestroyCalled())
    }

    @Test
    fun `it takes the finger only while one is on it`() {
        val page = page()
        var kept = 0
        val parent = object : FrameLayout(page.view.context) {
            override fun requestDisallowInterceptTouchEvent(disallow: Boolean) {
                if (disallow) kept++
            }
        }
        parent.addView(page.view, ViewGroup.LayoutParams(100, 100))
        page.hear("""{"card":"hold"}""")
        assertEquals(0, kept)

        page.view.onTouchEvent(MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 1f, 1f, 0))
        page.hear("""{"card":"hold"}""")
        assertEquals(1, kept)
    }

    @Test
    fun `a page whose process ends takes nothing with it`() {
        val page = page()
        assertTrue(shadowOf(page.view).webViewClient.onRenderProcessGone(page.view, object : android.webkit.RenderProcessGoneDetail() {
            override fun didCrash() = true
            override fun rendererPriorityAtExit() = 0
        }))
        assertEquals(1, gone)
    }
}
