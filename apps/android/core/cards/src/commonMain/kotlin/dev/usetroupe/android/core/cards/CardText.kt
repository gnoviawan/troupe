package dev.usetroupe.android.core.cards

/** The words a card's own drawing shares with the functions a program calls. */
object CardText {
    /**
     * [value] as English text. [kind] is `number`, `percent`, `currency` or `compact`; [decimals] is
     * the most it shows, and a currency always shows that many. A number that is not finite has none.
     */
    fun format(value: Double, kind: String = "number", decimals: Int? = null, currency: String? = null): String? = TODO()

    /** [value] without the digits binary fractions add past the twelfth: 0.1 * 3 is 0.3. */
    fun clean(value: Double): Double = TODO()

    /** The reader's day, `2026-12-24`. */
    fun today(world: CardWorld = CardWorld.Device): String = TODO()
}
