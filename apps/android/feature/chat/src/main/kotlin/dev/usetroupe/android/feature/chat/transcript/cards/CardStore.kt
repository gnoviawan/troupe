package dev.usetroupe.android.feature.chat.transcript.cards

import android.os.SystemClock
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.usetroupe.android.core.cards.CardAsk
import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardEdit
import dev.usetroupe.android.core.cards.CardForm
import dev.usetroupe.android.core.cards.CardPage
import dev.usetroupe.android.core.cards.CardReply
import dev.usetroupe.android.core.cards.CardRun
import dev.usetroupe.android.core.cards.CardOutcome
import dev.usetroupe.android.core.cards.CardView
import dev.usetroupe.android.core.cards.CardWorld
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * What the reader did in each card, by its key. The app keeps one for its whole life, outside any
 * screen, so a card is as they left it after scrolling away, leaving the chat or turning the phone.
 * It also keeps the last pages, so a row that comes back draws at its full height at once.
 *
 * Main thread only; pages open on [compute].
 */
class CardStore(
    internal val compute: CoroutineDispatcher = Dispatchers.Default,
    internal val world: CardWorld = CardWorld.Device,
    internal val clock: () -> Double = { SystemClock.elapsedRealtime() / 1000.0 },
) {
    private val cards = object : LinkedHashMap<String, CardState>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, CardState>): Boolean = size > MAX_CARDS
    }
    private val drawn = object : LinkedHashMap<String, CardState>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, CardState>): Boolean =
            (size > MAX_PAGES).also { if (it) eldest.value.drawn = null }
    }

    internal fun card(key: String): CardState {
        val card = cards.getOrPut(key) { CardState(key) }
        drawn[key] = card
        return card
    }

    /** Opens the page of a card that has none yet. */
    internal suspend fun openAhead(program: String, key: String) {
        val card = card(key)
        if (card.drawn != null) return
        val page = open(program, key, card.view, whole = true)
        if (card.drawn == null) card.show(page, settled = true)
    }

    /** Opens [program] as [view] left it, off the main thread. */
    internal suspend fun open(program: String, key: String, view: CardView, whole: Boolean): DrawnCard =
        withContext(compute) { DrawnCard.of(CardPage.open(program, key, view, whole, world)) }

    private companion object {
        const val MAX_CARDS = 256
        const val MAX_PAGES = 32
    }
}

private const val DOUBLE_TAP_SECONDS = 0.6

/** One card: what the reader did in it, and the page that shows it. */
@Stable
internal class CardState(val key: String) {
    var view by mutableStateOf(CardView())
        private set

    /** The page on screen. It is a moment behind [view] while the next one opens. */
    var drawn by mutableStateOf<DrawnCard?>(null)

    /** What its `HtmlView` pages were like when they last ran. */
    val pages = mutableStateMapOf<String, PageMemory>()

    /** Whether the last page on screen had a `Celebration` that came true. */
    var celebrated = false

    private var sentAt = Double.NEGATIVE_INFINITY

    fun edit(edit: CardEdit) {
        view = view.apply(edit)
    }

    /** Takes a tool's answer, and returns what the steps that waited for it ask of the app. */
    fun answer(call: CardCall, reply: CardReply, world: CardWorld): List<CardAsk> = take(view.answer(call, reply, world))

    /** The reader's word on a call that waits for it. */
    fun decide(call: CardCall, allow: Boolean): List<CardAsk> = take(view.decide(call, allow))

    private fun take(outcome: CardOutcome): List<CardAsk> {
        view = outcome.view
        return outcome.asks
    }

    /**
     * Runs a button's steps in the card and returns what they ask of the app. The second tap of a
     * double tap sends nothing: one press is one message.
     */
    fun press(run: CardRun, form: CardForm?, world: CardWorld, now: Double): Pressed {
        val asks = take(view.press(run, form, world))
        if (asks.none { it is CardAsk.Send }) return Pressed(asks, again = false)
        val again = now - sentAt < DOUBLE_TAP_SECONDS
        sentAt = now
        return Pressed(if (again) asks.filterNot { it is CardAsk.Send } else asks, again)
    }

    /** What a press asks of the app. [again]: it was the second tap of a double tap, and its message was dropped. */
    class Pressed(val asks: List<CardAsk>, val again: Boolean)

    /** Moves countdowns and notices to [now], and says when to do it next. */
    fun tick(now: Double): Double? {
        val tick = view.tick(now)
        view = tick.view
        return tick.next
    }

    /** Shows [next], unless it draws nothing while the reply still grows: then the last good page stays. */
    fun show(next: DrawnCard, settled: Boolean) {
        if (settled || next.root != null || drawn?.root == null) drawn = next
    }
}
