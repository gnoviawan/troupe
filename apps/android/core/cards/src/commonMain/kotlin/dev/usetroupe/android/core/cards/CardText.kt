package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.functions.cleaned
import dev.usetroupe.android.core.cards.functions.format
import dev.usetroupe.android.core.cards.functions.iso
import dev.usetroupe.android.core.cards.functions.localDay
import dev.usetroupe.android.core.cards.lang.CardFault

/** The words a card's own drawing shares with the functions a program calls. */
object CardText {
    /**
     * [value] as English text. [kind] is `number`, `percent`, `currency` or `compact`; [decimals] is
     * the most it shows, and a currency always shows that many. A number that is not finite has none.
     */
    fun format(value: Double, kind: String = "number", decimals: Int? = null, currency: String? = null): String? = try {
        format(value, kind, decimals?.toDouble(), currency)
    } catch (_: CardFault) {
        null
    }

    /** [value] without the digits binary fractions add past the twelfth: 0.1 * 3 is 0.3. */
    fun clean(value: Double): Double = cleaned(value)

    /** The reader's day, `2026-12-24`. */
    fun today(world: CardWorld = CardWorld.Device): String = iso(localDay(world, world.now))
}
