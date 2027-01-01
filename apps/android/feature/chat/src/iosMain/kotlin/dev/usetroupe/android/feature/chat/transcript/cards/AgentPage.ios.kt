package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.viewinterop.UIKitInteropProperties
import androidx.compose.ui.viewinterop.UIKitView
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.cinterop.readValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonPrimitive
import platform.CoreGraphics.CGRectZero
import platform.Foundation.NSBundle
import platform.Foundation.NSString
import platform.Foundation.NSUTF8StringEncoding
import platform.Foundation.stringWithContentsOfFile
import platform.UIKit.UIColor
import platform.UIKit.UIScrollViewContentInsetAdjustmentBehavior
import platform.UIKit.endEditing
import platform.WebKit.WKContentWorld
import platform.WebKit.WKNavigation
import platform.WebKit.WKNavigationAction
import platform.WebKit.WKNavigationActionPolicy
import platform.WebKit.WKNavigationDelegateProtocol
import platform.WebKit.WKScriptMessage
import platform.WebKit.WKScriptMessageHandlerProtocol
import platform.WebKit.WKUserContentController
import platform.WebKit.WKWebView
import platform.WebKit.WKWebViewConfiguration
import platform.WebKit.WKWebsiteDataStore
import platform.darwin.NSObject

@Composable
internal actual fun rememberAgentPages(): AgentPages = remember { AgentPages(::AgentPage) }

/**
 * One page an agent wrote, running. The [WKWebView] holds `card_shell.html`, a document of our own at
 * an opaque origin, and the page is in a frame of that, sandboxed to scripts alone. The page is
 * given nothing of the app: what it says comes over a message port to [OurWorld], whose scripts and
 * handler no page sees, and only a height and that it went to another address.
 */
private class AgentPage(
    private val html: String,
    private val title: String,
    private var news: AgentPageNews,
    private val events: AgentPageEvents,
) : RunningPage {
    private var open = false
    private var closed = false
    private val scope = CoroutineScope(Dispatchers.Main.immediate)
    private lateinit var frame: PageFrame
    private val guard = Guard()
    private val ear = Ear()

    private val view = WKWebView(
        frame = CGRectZero.readValue(),
        configuration = WKWebViewConfiguration().apply {
            websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore()
            userContentController.addScriptMessageHandler(ear, contentWorld = OurWorld, name = EAR)
        },
    ).apply {
        navigationDelegate = guard
        // A preview would load the address that a finger rests on.
        allowsLinkPreview = false
        opaque = false
        scrollView.scrollEnabled = false
        scrollView.backgroundColor = UIColor.clearColor
        scrollView.contentInsetAdjustmentBehavior = UIScrollViewContentInsetAdjustmentBehavior.UIScrollViewContentInsetAdjustmentNever
    }

    init {
        scope.launch {
            frame = PageFrames.await() ?: return@launch events.onGone()
            view.loadHTMLString(frame.shell, baseURL = null)
        }
    }

    override fun tell(next: AgentPageNews) {
        if (next == news) return
        news = next
        if (open) send(agentPageUpdate(next))
    }

    /** WebKit slows the clocks of a page that is hidden and draws nothing for it. */
    override fun rest(resting: Boolean) {
        if (!closed && view.hidden != resting) view.hidden = resting
    }

    override fun clearFocus() {
        view.endEditing(true)
    }

    @Composable
    override fun Frame(modifier: Modifier) {
        // The view shines through a hole in what Compose draws, so nothing of the card is behind it.
        val ground = TroupeTheme.colors.background
        UIKitView(
            factory = { view },
            modifier = modifier,
            update = { it.backgroundColor = ground.toUi() },
            properties = UIKitInteropProperties(isInteractive = true, isNativeAccessibilityEnabled = true),
        )
    }

    override fun close() {
        if (closed) return
        closed = true
        scope.cancel()
        view.navigationDelegate = null
        // The view holds its handler, which holds this.
        view.configuration.userContentController.removeScriptMessageHandlerForName(EAR, contentWorld = OurWorld)
        view.stopLoading()
        view.loadHTMLString("", baseURL = null)
    }

    private fun begin() {
        if (open || closed) return
        open = true
        view.evaluateJavaScript(PORT, inFrame = null, inContentWorld = OurWorld, completionHandler = null)
        send(agentPageOpening(html, title, news, script = frame.script))
    }

    private fun send(message: String) =
        view.evaluateJavaScript("say(${JsonPrimitive(message)})", inFrame = null, inContentWorld = OurWorld, completionHandler = null)

    private inner class Ear : NSObject(), WKScriptMessageHandlerProtocol {
        override fun userContentController(userContentController: WKUserContentController, didReceiveScriptMessage: WKScriptMessage) {
            if (closed) return
            when (val word = pageWord(didReceiveScriptMessage.body as? String)) {
                is PageWord.Height -> events.onHeight(word.dp)
                PageWord.Left -> events.onLeft()
                // Compose gives a finger that rests for a moment to the page as it is, and a quick one to the chat.
                PageWord.Hold, null -> Unit
            }
        }
    }

    private inner class Guard : NSObject(), WKNavigationDelegateProtocol {
        override fun webView(webView: WKWebView, didFinishNavigation: WKNavigation?) = begin()

        /** Only the first load is the shell, and only the shell fills its frame; nothing goes elsewhere. */
        override fun webView(webView: WKWebView, decidePolicyForNavigationAction: WKNavigationAction, decisionHandler: (WKNavigationActionPolicy) -> Unit) {
            val own = if (decidePolicyForNavigationAction.targetFrame?.mainFrame == true) !open else decidePolicyForNavigationAction.request.URL?.absoluteString == "about:srcdoc"
            decisionHandler(if (own) WKNavigationActionPolicy.WKNavigationActionPolicyAllow else WKNavigationActionPolicy.WKNavigationActionPolicyCancel)
        }

        override fun webViewWebContentProcessDidTerminate(webView: WKWebView) = events.onGone()
    }
}

private const val EAR = "card"
private val OurWorld = WKContentWorld.worldWithName("troupe")

/** The shell's port, as Android's web view hands it over. */
private const val PORT = """
const { port1, port2 } = new MessageChannel()
port1.onmessage = ({ data }) => webkit.messageHandlers.$EAR.postMessage(data)
globalThis.say = (message) => port1.postMessage(message)
postMessage('', '*', [port2])
"""

/** What stands around every page. */
private class PageFrame(val shell: String, val script: String)

private val PageFrames = CoroutineScope(Dispatchers.IO).async(start = CoroutineStart.LAZY) {
    PageFrame(shell = agentShell(raw("card_shell.html") ?: return@async null), script = raw("card_page.js") ?: return@async null)
}

/** A file of `src/androidMain/res/raw`, which the app carries as a folder (`apps/ios/project.yml`). */
private fun raw(name: String): String? =
    NSString.stringWithContentsOfFile("${NSBundle.mainBundle.resourcePath}/raw/$name", NSUTF8StringEncoding, null)

private fun Color.toUi() = UIColor(red = red.toDouble(), green = green.toDouble(), blue = blue.toDouble(), alpha = alpha.toDouble())
