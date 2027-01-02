package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import dev.usetroupe.android.core.cards.CardAsk
import dev.usetroupe.android.core.cards.CardEdit
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardHeld
import dev.usetroupe.android.core.cards.CardPage
import dev.usetroupe.android.core.design.ShimmerText
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalProseStreaming
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCodeBlock
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.conflate

/** The second is what the language's own documents write. */
private val CardLanguages = setOf("openui", "openui-lang")

/** Whether a top-level fence is a card's program. */
internal fun isCard(block: MdCodeBlock): Boolean =
    block.language?.lowercase() in CardLanguages && !block.code.longerThan(CardPage.MAX_PROGRAM)

private fun String.longerThan(bytes: Int): Boolean = length > bytes || (length * 3 > bytes && encodeToByteArray().size > bytes)

/** What the page on screen has to show. */
@Immutable
private data class Wanted(val program: String, val whole: Boolean, val settled: Boolean)

/**
 * The card an `openui` fence draws, keyed [key] among all chats. While the fence still arrives the
 * last good page stays on screen, and before the first one a quiet line says that a card is coming.
 * A fence that is complete and draws nothing is [code].
 */
@Composable
internal fun ReplyCard(block: MdCodeBlock, key: String, hooks: CardHooks, code: @Composable () -> Unit) {
    val streaming = LocalProseStreaming.current
    val card = remember(hooks.store, key) { hooks.store.card(key) }
    val text = Wanted(block.code, whole = !streaming, settled = block.closed || !streaming)
    val latest by rememberUpdatedState(text)
    val currentHooks by rememberUpdatedState(hooks)

    LaunchedEffect(card, hooks.store) {
        snapshotFlow { latest to card.view }.conflate().collect { (wanted, view) ->
            val shown = card.drawn?.page
            if (shown == null || shown.program != wanted.program || shown.whole != wanted.whole || shown.view != view) {
                card.show(hooks.store.open(wanted.program, key, view, wanted.whole), wanted.settled)
            }
            // A page that opened while an answer came still needs what was answered. The next one follows.
            card.drawn?.page?.takeIf { it.view == card.view && it.needed.isNotEmpty() }?.let { currentHooks.onReads(key, it.needed) }
        }
    }
    CardClock(card, hooks.store)

    val drawn = card.drawn
    val root = drawn?.root
    when {
        root != null -> CardBody(card, drawn, root, streaming, settled = text.settled, hooks)
        text.settled && drawn?.page?.program == text.program -> code()
        else -> ShimmerText("Drawing the card", Modifier.heightIn(min = 24.dp))
    }
}

/** Moves the card's countdowns and notices, only while it is on screen. */
@Composable
private fun CardClock(card: CardState, store: CardStore) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(card, store, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            snapshotFlow { card.view }.collectLatest {
                val next = card.tick(store.clock()) ?: return@collectLatest
                delay(((next - store.clock()) * 1000).toLong().coerceAtLeast(1))
                card.tick(store.clock())
            }
        }
    }
}

@Composable
private fun CardBody(card: CardState, drawn: DrawnCard, root: CardElement, streaming: Boolean, settled: Boolean, hooks: CardHooks) {
    val actions = LocalMarkdownActions.current
    val currentActions by rememberUpdatedState(actions)
    val currentHooks by rememberUpdatedState(hooks)
    val reading = LocalCardReading.current
    // What `reading.acts` was after the last press in this card.
    var pressed by remember(card) { mutableIntStateOf(-1) }
    // The question under the card has the one filled button while it waits.
    val asks = card.view.held.any { it is CardHeld.Asks }
    val face = remember(card, drawn, streaming, reading, asks) {
        CardFace(
            page = drawn.page,
            streaming = streaming,
            fills = drawn.fills && !asks,
            now = card::view,
            edit = {
                reading.touched()
                card.edit(it)
            },
            press = { run, form ->
                val store = currentHooks.store
                val done = card.press(run, form, store.world, store.clock())
                if (!done.again) reading.touched()
                val since = reading.acts
                pressed = since
                done.asks.forEach { answer(it, currentHooks, currentActions, reading, since) }
            },
        )
    }
    val celebrating = remember(drawn) { celebrates(root) }
    Box(Modifier.fillMaxWidth()) {
        Column(
            Modifier.fillMaxWidth().semantics { isTraversalGroup = true },
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            key(drawn.page.list) { CardScope(face, ROOT).Element(root) }
            if (settled && (drawn.page.broken || drawn.cut)) Note("Part of this card could not be drawn.")
            if (!streaming) {
                CardToolRows(
                    held = card.view.held,
                    needed = drawn.page.needed,
                    running = card.view.running,
                    waits = { pressed == reading.acts },
                    onAgain = {
                        reading.touched()
                        card.edit(CardEdit.Retry(it.statement))
                    },
                    onDecide = { call, allow ->
                        reading.touched()
                        val since = reading.acts
                        pressed = since
                        card.decide(call, allow).forEach { answer(it, currentHooks, currentActions, reading, since) }
                    },
                )
            }
        }
        Confetti(card, celebrating, Modifier.matchParentSize())
    }
}

@Composable
private fun Note(words: String) = CardWords(words, TroupeTheme.typography.caption, TroupeTheme.colors.mutedForeground)

/** The place of a card's outermost component. */
private const val ROOT = "0"

/** [since] is what [CardReading.acts] was when the reader asked for this. */
private fun answer(ask: CardAsk, hooks: CardHooks, actions: MarkdownActions, reading: CardReading, since: Int): Unit = when (ask) {
    is CardAsk.Send -> {
        reading.sent(since)
        hooks.onSend(ask.text)
    }
    is CardAsk.OpenUrl -> actions.onExternalLink(ask.url)
    is CardAsk.Copy -> actions.onCopy(ask.text)
    is CardAsk.Call -> hooks.onCall(ask) { answer(it, hooks, actions, reading, since) }
}
