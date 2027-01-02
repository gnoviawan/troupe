package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardPage
import dev.usetroupe.android.core.cards.CardValue

/** How many components one card draws, counting each use of a shared one (Rune's `MAX_ELEMENTS`). */
internal const val MAX_ELEMENTS = 1500

/** How deep a card's components nest (Rune's `MAX_DEPTH`). */
internal const val MAX_DEPTH = 24

/**
 * A page and what of it draws: [root] without what is over the limits, whether that left something
 * out ([cut]), and whether it has one filled button at the most ([fills]).
 */
internal class DrawnCard(val page: CardPage, val root: CardElement?, val cut: Boolean, val fills: Boolean) {
    companion object {
        fun of(page: CardPage): DrawnCard {
            val limits = CardLimits(cardDrawings(page.list).keys)
            val root = page.root?.let { limits.keep(it, depth = 1) }
            return DrawnCard(page, root, limits.cut, fills = limits.filled < 2)
        }
    }
}

/**
 * Leaves out what is past [MAX_ELEMENTS] or [MAX_DEPTH], with a null in its place so the others keep
 * theirs. Only [counted] components count: a list's item or a chart's series is part of another one.
 */
internal class CardLimits(private val counted: Set<String>) {
    private var left = MAX_ELEMENTS
    var cut = false
        private set

    /** How many buttons ask to be filled, without those of a dialog, which is a card of its own. */
    var filled = 0
        private set

    fun keep(element: CardElement, depth: Int): CardElement? {
        val counts = element.name in counted
        if (counts && (left == 0 || depth > MAX_DEPTH)) {
            cut = true
            return null
        }
        if (counts) left--
        if (element.name == "Button" && element.asksToFill()) filled++
        val before = filled
        var changed = false
        val props = element.props.mapValues { (_, value) ->
            keep(value, if (counts) depth + 1 else depth).also { if (it !== value) changed = true }
        }
        if (element.name == "Modal") filled = before
        return if (changed) element.copy(props = props) else element
    }

    private fun keep(value: CardValue, depth: Int): CardValue = when (value) {
        is CardElement -> keep(value, depth) ?: CardValue.Null
        is CardValue.Items -> {
            val items = value.items.map { keep(it, depth) }
            if (items.indices.all { items[it] === value.items[it] }) value else CardValue.Items(items)
        }
        else -> value
    }
}

/** A `solid` or, on the standard list, `primary` button. It is what a button is without a variant. */
internal fun CardElement.asksToFill(): Boolean = text("variant").let { it.isEmpty() || it == "solid" || it == "primary" }
