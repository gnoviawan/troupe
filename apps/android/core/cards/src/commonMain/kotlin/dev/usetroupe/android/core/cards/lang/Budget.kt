package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardProblem
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.depth
import dev.usetroupe.android.core.cards.weight

/** How many steps one evaluation may take. An `@Each` in an `@Each` adds up fast. */
private const val MAX_STEPS = 1_000_000

/** About how many list items, letters and fields one evaluation may read or copy: a second's work for a slow phone. */
private const val MAX_WORK = 20_000_000

/** What a component costs of [MAX_WORK]. It keeps the most one card holds near 50,000 of them. */
internal const val ELEMENT_WORK = 400

/** How deep an evaluation may go. A lowered program nests at most 100 deep, and its state can add to that. */
private const val MAX_FRAMES = 150

/** The most one value may hold, counting a shared part each time it is used. */
private const val MAX_WEIGHT = 1_000_000

/** The longest text one value may hold, in characters. */
private const val MAX_TEXT = 1_000_000

/** What is left of the work one evaluation may do. Once it is [spent], everything is null. */
internal class Budget {
    private var steps = 0
    private var work = 0L
    private var frames = 0

    /** What was left out, once something was. */
    var cut: CardProblem? = null
        private set

    var spent = false
        private set

    fun step(): Boolean {
        if (++steps > MAX_STEPS) spend()
        return !spent
    }

    fun work(units: Int): Boolean {
        work += units
        if (work > MAX_WORK) spend()
        return !spent
    }

    private fun spend() {
        spent = true
        cut("too-large", "The page took too long to work out; the rest is left out", "Use smaller lists, and fewer nested @Each")
    }

    private fun cut(code: String, message: String, hint: String) {
        if (cut == null) cut = CardProblem(code, message, CardProblem.Source.Runtime, hint = hint)
    }

    private fun tooDeep() = cut("too-deep", TOO_DEEP, "Keep a value from holding itself, and nesting shallow")

    /** Runs [work] one level deeper, or gives [cutOff] when that is too deep. */
    inline fun <T> nested(cutOff: T, work: () -> T): T {
        if (!enter()) return cutOff
        return work().also { leave() }
    }

    fun enter(): Boolean {
        if (frames >= MAX_FRAMES) {
            tooDeep()
            return false
        }
        frames++
        return true
    }

    fun leave() {
        frames--
    }

    /** [value], or null when it is more than one value may be. */
    fun hold(value: CardValue): CardValue {
        if (value.depth > MAX_LEVELS) {
            tooDeep()
            return CardValue.Null
        }
        if (value.weight > MAX_WEIGHT || (value is CardValue.Text && value.value.length > MAX_TEXT)) {
            cut("too-large", "A value grew too large to keep, so it is left out", "Use smaller lists and shorter texts")
            return CardValue.Null
        }
        return value
    }
}
