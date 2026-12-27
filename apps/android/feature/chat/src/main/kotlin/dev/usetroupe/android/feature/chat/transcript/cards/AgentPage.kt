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
import dev.usetroupe.android.feature.chat.R
import java.io.ByteArrayInputStream
import kotlin.math.roundToInt
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/** The script hosts the published card library allows a page. */
private val ScriptHosts = listOf("cdn.jsdelivr.net", "unpkg.com", "cdnjs.cloudflare.com", "esm.sh")

private val Cdns = ScriptHosts.joinToString(" ") { "https://$it" }

/** What a page may load, as Rune's (`cards/page.rs`). */
internal val AgentPagePolicy: String =
    "default-src 'none'; script-src 'unsafe-inline' $Cdns; style-src 'unsafe-inline' $Cdns; font-src data:; img-src data: blob:; " +
        "media-src data: blob:; connect-src $Cdns; frame-src 'none'; form-action 'none'; base-uri 'none'"

/** The whole document of a page: the policy first, so that it covers all of the agent's [html], then [script]. */
internal fun agentDocument(html: String, dark: Boolean, script: String): String =
    "<!doctype html><html style=\"color-scheme:${scheme(dark)}\"><meta charset=\"utf-8\">" +
        "<meta http-equiv=\"Content-Security-Policy\" content=\"$AgentPagePolicy\">" +
        "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">" +
        "<style>html,body{margin:0}body{font:14px/1.5 system-ui,sans-serif}</style><script>$script</script>$html"

private fun scheme(dark: Boolean) = if (dark) "dark" else "light"

/** Whether a page may ask for [uri]. */
internal fun agentPageMayLoad(uri: Uri): Boolean = when (uri.scheme) {
    "https" -> uri.host in ScriptHosts && uri.port in setOf(-1, 443) && uri.userInfo == null
    "data", "blob", "about" -> true
    else -> false
}

/** What a page is told: the theme and the card's numbers. */
internal data class AgentPageNews(val dark: Boolean, val data: Map<String, Double>)

/**
 * One page an agent wrote, running. The [WebView] holds `card_shell.html`, a document of our own at
 * an opaque origin, and the page is in a frame of that, sandboxed to scripts alone. The page is
 * given nothing of the app: what it says comes over a message port, and only a height, that it
 * wants the finger, and that it went to another address.
 *
 * Main thread only. Throws where the phone has no web view.
 */
@SuppressLint("ViewConstructor")
internal class AgentPage(
    context: Context,
    private val html: String,
    private val title: String,
    private var news: AgentPageNews,
    private val onHeight: (Float) -> Unit,
    private val onLeft: () -> Unit,
    private val onGone: () -> Unit,
) {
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
        val shell = context.raw(R.raw.card_shell).replace("{{policy}}", AgentPagePolicy)
        view.loadDataWithBaseURL(null, shell, "text/html", "utf-8", null)
    }

    fun tell(next: AgentPageNews) {
        if (next == news) return
        news = next
        port?.send(buildJsonObject { putNews() })
    }

    /** Stops its clocks and drawings while nobody sees it. */
    fun rest(resting: Boolean) {
        if (closed) return
        if (resting) view.onPause() else view.onResume()
    }

    fun close() {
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
        ours.send(
            buildJsonObject {
                put("html", agentDocument(html, news.dark, view.context.raw(R.raw.card_page)))
                put("title", title)
                putNews()
            },
        )
    }

    /** Whatever the page sends ends here, so nothing of it is trusted to be what it should. */
    internal fun hear(message: String?) {
        if (closed || message == null || message.length > LONGEST_MESSAGE) return
        val said = runCatching { Json.parseToJsonElement(message) as? JsonObject }.getOrNull() ?: return
        when ((said["card"] as? JsonPrimitive)?.contentOrNull) {
            "height" -> (said["height"] as? JsonPrimitive)?.doubleOrNull?.takeIf { it.isFinite() && it > 0 }?.let { onHeight(it.toFloat()) }
            "hold" -> if (touched) view.parent?.requestDisallowInterceptTouchEvent(true)
            "left" -> onLeft()
        }
    }

    private fun kotlinx.serialization.json.JsonObjectBuilder.putNews() {
        putJsonObject("now") {
            put("scheme", scheme(news.dark))
            putJsonObject("data") { news.data.forEach { (name, number) -> put(name, number) } }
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
            onGone()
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

    private companion object {
        const val LONGEST_MESSAGE = 200
    }
}

private fun WebMessagePort.send(message: JsonObject) = postMessage(WebMessage(message.toString()))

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
