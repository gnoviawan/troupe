package dev.usetroupe.android.feature.chat.transcript.cards

import android.view.View
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.ComposerButtonStyle

/** `HtmlView`: a page an agent wrote, with its own script. */
internal val ToolPage: Map<String, CardDrawing> = drawings {
    draw("HtmlView") { PageView(it) }
}

/** The heights a page may have, in dp. One that states none starts at [START] and then fits. */
private const val LEAST = 80f
private const val MOST = 2400f
private const val START = 360f

/** What a card remembers of a page after its row is gone: a page that comes back has its height at once. */
internal data class PageMemory(val height: Float? = null, val end: PageEnd? = null)

/** Why a page does not run. */
internal enum class PageEnd(val words: String) {
    Left("This page tried to open another one, so it was closed."),
    Stopped("This page stopped working, so it was closed."),
    NoWebView("This phone has no web view to run this page in."),
}

@Composable
private fun CardScope.PageView(element: CardElement) {
    val html = element.text("html")
    if (html.isBlank()) return
    val title = element.text("title").ifBlank { "Interactive view" }
    // A page still being written would start over with every word.
    if (streaming) {
        PageWords(title, "Preparing the interactive view…")
        return
    }
    val store = LocalCardHooks.current?.store ?: return
    val pages = remember(store, page.card) { store.card(page.card).pages }
    val key = "$place/${html.hashCode()}"
    val memory = pages[key] ?: PageMemory()
    val end = memory.end
    if (end != null) {
        PageWords(title, end.words) {
            if (end == PageEnd.Stopped) CallButton("Open again", ComposerButtonStyle.Secondary) { pages[key] = memory.copy(end = null) }
        }
        return
    }
    val stated = element.number("height")?.toFloat()?.takeIf { it > 0f }?.coerceIn(LEAST, MOST)
    val height = stated ?: memory.height ?: START
    val news = AgentPageNews(TroupeTheme.colors.isDark, pageData(element))
    val context = LocalContext.current
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    var visible by remember { mutableStateOf(false) }
    var running by remember(key) { mutableStateOf<AgentPage?>(null) }
    fun remembers(change: PageMemory.() -> PageMemory) {
        pages[key] = (pages[key] ?: PageMemory()).change()
    }
    fun ends(why: PageEnd) {
        running?.view?.clearFocus()
        remembers { copy(end = why) }
    }

    DisposableEffect(key) { onDispose { running?.close() } }
    if (visible) {
        LaunchedEffect(key) {
            if (running != null) return@LaunchedEffect
            // Its own border is part of the height.
            val measured = { height: Float -> remembers { copy(height = (height + 2f).coerceIn(LEAST, MOST)) } }
            running = runCatching {
                AgentPage(context, html, title, news, measured, onLeft = { ends(PageEnd.Left) }, onGone = { ends(PageEnd.Stopped) })
            }.getOrElse {
                ends(PageEnd.NoWebView)
                null
            }
        }
    }
    val shape = RoundedCornerShape(8.dp)
    Box(
        Modifier
            .fillMaxWidth()
            .height(height.dp)
            .onGloballyPositioned { visible = !it.boundsInWindow().isEmpty }
            .border(TroupeHairline.Regular, TroupeTheme.colors.border, shape)
            .padding(TroupeHairline.Regular)
            .clip(shape)
            .semantics { contentDescription = title }
            .then(running?.let { LosesFocusFirst(it.view) } ?: Modifier),
    ) {
        running?.let { agent ->
            val resting = !visible || !lifecycle.isAtLeast(Lifecycle.State.STARTED)
            SideEffect {
                agent.tell(news)
                agent.rest(resting)
            }
            AndroidView(factory = { agent.view }, modifier = Modifier.fillMaxSize())
        }
    }
}

/**
 * Takes the focus from [view], a view inside this element, before the element goes. Android looks
 * for the next one to focus as soon as a focused view is removed, which has Compose lay out a tree
 * that still has this element in it, and the next frame then crashes on it.
 */
private data class LosesFocusFirst(val view: View) : ModifierNodeElement<LosesFocusFirst.Node>() {
    override fun create() = Node(view)

    override fun update(node: Node) {
        node.view = view
    }

    class Node(var view: View) : Modifier.Node() {
        override fun onDetach() = view.clearFocus()
    }
}

/** The finite numbers of a page's `data`, all that it is told of the card. */
private fun CardScope.pageData(element: CardElement): Map<String, Double> {
    val fields = (page.value(element, "data") as? CardValue.Fields)?.fields.orEmpty()
    return fields.mapNotNull { (name, value) -> (value as? CardValue.Num)?.value?.takeIf(Double::isFinite)?.let { name to it } }.toMap()
}

@Composable
private fun PageWords(title: String, words: String, action: @Composable () -> Unit = {}) {
    Column(
        Modifier
            .fillMaxWidth()
            .border(TroupeHairline.Regular, TroupeTheme.colors.border, RoundedCornerShape(8.dp))
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        CardWords(title)
        CardWords(words, TroupeTheme.typography.caption, cardInk().quiet)
        action()
    }
}
