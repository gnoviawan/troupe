package dev.usetroupe.android.feature.chat.transcript.cards

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup.LayoutParams
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.webkit.ConsoleMessage
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebMessage
import android.webkit.WebMessagePort
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.webkit.WebViewRenderProcess
import android.webkit.WebViewRenderProcessClient
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import dev.usetroupe.android.feature.chat.R
import java.io.ByteArrayInputStream
import kotlin.math.roundToInt

@Composable
internal actual fun rememberAgentPages(): AgentPages {
    val context = LocalContext.current
    return remember(context) { AgentPages { html, title, news, events -> AgentPage(context, html, title, news, events) } }
}

/** Whether a page may ask for [uri]. */
internal fun agentPageMayLoad(uri: Uri): Boolean = when (uri.scheme) {
    "https" -> uri.host in ScriptHosts && uri.port in setOf(-1, 443) && uri.userInfo == null
    "data", "blob", "about" -> true
    else -> false
}

/**
 * One page an agent wrote, running. The [WebView] holds `card_shell.html`, a document of our own at
 * an opaque origin, and the page is in a frame of that, sandboxed to scripts alone. The page is
 * given nothing of the app: what it says comes over a message port, and only a height, that it
 * wants the finger, and that it went to another address.
 */
@SuppressLint("ViewConstructor")
internal class AgentPage(
    context: Context,
    private val html: String,
    private val title: String,
    private var news: AgentPageNews,
    private val events: AgentPageEvents,
) : RunningPage {
    private var port: WebMessagePort? = null
    private var touched = false
    private var closed = false

    val view: WebView = object : WebView(context) {
        override fun onTouchEvent(event: MotionEvent): Boolean {
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> touched = true
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> touched = false
            }
            return super.onTouchEvent(event)
        }
    }

    init {
        view.setUp()
        view.webViewClient = Guard()
        view.webChromeClient = Quiet
        if (Build.VERSION.SDK_INT >= 29) view.webViewRenderProcessClient = EndsAHang
        val shell = agentShell(context.raw(R.raw.card_shell))
        view.loadDataWithBaseURL(null, shell, "text/html", "utf-8", null)
    }

    override fun tell(next: AgentPageNews) {
        if (next == news) return
        news = next
        port?.send(agentPageUpdate(next))
    }

    override fun rest(resting: Boolean) {
        if (closed) return
        if (resting) view.onPause() else view.onResume()
    }

    override fun clearFocus() = view.clearFocus()

    @Composable
    override fun Frame(modifier: Modifier) = AndroidView(factory = { view }, modifier = modifier)

    override fun close() {
        if (closed) return
        closed = true
        port?.close()
        port = null
        view.destroy()
    }

    private fun open() {
        if (port != null || closed) return
        val (ours, theirs) = view.createWebMessageChannel()
        port = ours
        ours.setWebMessageCallback(
            object : WebMessagePort.WebMessageCallback() {
                override fun onMessage(port: WebMessagePort, message: WebMessage) = hear(message.data)
            },
            Handler(Looper.getMainLooper()),
        )
        view.postWebMessage(WebMessage("", arrayOf(theirs)), Uri.parse("*"))
        ours.send(agentPageOpening(html, title, news, script = view.context.raw(R.raw.card_page)))
    }

    internal fun hear(message: String?) {
        if (closed) return
        when (val word = pageWord(message)) {
            is PageWord.Height -> events.onHeight(word.dp)
            PageWord.Hold -> if (touched) view.parent?.requestDisallowInterceptTouchEvent(true)
            PageWord.Left -> events.onLeft()
            null -> Unit
        }
    }

    private inner class Guard : WebViewClient() {
        // Only the first load is the shell; nothing in it goes elsewhere.
        override fun onPageFinished(view: WebView, url: String?) = open()

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean = true

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
            if (agentPageMayLoad(request.url)) null else WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0)))

        // Not answering true ends the app with the page.
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            events.onGone()
            return true
        }
    }

    /** A page's console is the agent's words and the card's data, so it stays out of the phone's log. */
    private object Quiet : WebChromeClient() {
        override fun onConsoleMessage(message: ConsoleMessage): Boolean = true
    }

    @RequiresApi(29)
    private object EndsAHang : WebViewRenderProcessClient() {
        override fun onRenderProcessUnresponsive(view: WebView, renderer: WebViewRenderProcess?) {
            renderer?.terminate()
        }

        override fun onRenderProcessResponsive(view: WebView, renderer: WebViewRenderProcess?) = Unit
    }
}

private fun WebMessagePort.send(message: String) = postMessage(WebMessage(message))

private fun Context.raw(id: Int): String = resources.openRawResource(id).use { it.readBytes().decodeToString() }

@SuppressLint("SetJavaScriptEnabled")
private fun WebView.setUp() {
    // One that wraps its content has a page of no height, and Compose has them wrap.
    layoutParams = LayoutParams(MATCH_PARENT, MATCH_PARENT)
    setBackgroundColor(Color.TRANSPARENT)
    isVerticalScrollBarEnabled = false
    isHorizontalScrollBarEnabled = false
    overScrollMode = View.OVER_SCROLL_NEVER
    importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
    android.webkit.CookieManager.getInstance().setAcceptThirdPartyCookies(this, false)
    settings.apply {
        javaScriptEnabled = true
        allowFileAccess = false
        allowContentAccess = false
        @Suppress("DEPRECATION")
        allowFileAccessFromFileURLs = false
        @Suppress("DEPRECATION")
        allowUniversalAccessFromFileURLs = false
        domStorageEnabled = false
        setGeolocationEnabled(false)
        javaScriptCanOpenWindowsAutomatically = false
        setSupportMultipleWindows(false)
        mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        mediaPlaybackRequiresUserGesture = true
        setSupportZoom(false)
        textZoom = (resources.configuration.fontScale * 100).roundToInt()
    }
}
