package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/** One page an agent wrote, running in a web view of the phone. Main thread only. */
internal interface RunningPage {
    fun tell(next: AgentPageNews)

    /** Stops its clocks and drawings while nobody sees it. */
    fun rest(resting: Boolean)
    fun clearFocus()
    fun close()

    @Composable
    fun Frame(modifier: Modifier)
}

/** What a page has the card do. */
internal class AgentPageEvents(
    val onHeight: (Float) -> Unit,
    /** It went to another address. */
    val onLeft: () -> Unit,
    /** The phone ended it. */
    val onGone: () -> Unit,
)

/** Starts a page. Throws where the phone has no web view. */
internal fun interface AgentPages {
    fun start(html: String, title: String, news: AgentPageNews, events: AgentPageEvents): RunningPage
}

@Composable
internal expect fun rememberAgentPages(): AgentPages

/** The script hosts the published card library allows a page. */
internal val ScriptHosts = listOf("cdn.jsdelivr.net", "unpkg.com", "cdnjs.cloudflare.com", "esm.sh")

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

/** What a page is told: the theme and the card's numbers. */
internal data class AgentPageNews(val dark: Boolean, val data: Map<String, Double>)

/** `card_shell.html` as the web view loads it. */
internal fun agentShell(file: String): String = file.replace("{{policy}}", AgentPagePolicy)

/** The first message to the shell. [script] is `card_page.js`. */
internal fun agentPageOpening(html: String, title: String, news: AgentPageNews, script: String): String = buildJsonObject {
    put("html", agentDocument(html, news.dark, script))
    put("title", title)
    putNews(news)
}.toString()

/** Every later message to the shell. */
internal fun agentPageUpdate(news: AgentPageNews): String = buildJsonObject { putNews(news) }.toString()

private fun JsonObjectBuilder.putNews(news: AgentPageNews) {
    putJsonObject("now") {
        put("scheme", scheme(news.dark))
        putJsonObject("data") { news.data.forEach { (name, number) -> put(name, number) } }
    }
}

/** What a page may say. */
internal sealed interface PageWord {
    data class Height(val dp: Float) : PageWord

    /** It wants the finger that is on it. */
    data object Hold : PageWord

    data object Left : PageWord
}

private const val LONGEST_MESSAGE = 200

/** Whatever a page sends ends here, so nothing of it is trusted to be what it should. */
internal fun pageWord(message: String?): PageWord? {
    if (message == null || message.length > LONGEST_MESSAGE) return null
    val said = runCatching { Json.parseToJsonElement(message) as? JsonObject }.getOrNull() ?: return null
    return when ((said["card"] as? JsonPrimitive)?.contentOrNull) {
        "height" -> (said["height"] as? JsonPrimitive)?.doubleOrNull?.takeIf { it.isFinite() && it > 0 }?.let { PageWord.Height(it.toFloat()) }
        "hold" -> PageWord.Hold
        "left" -> PageWord.Left
        else -> null
    }
}
