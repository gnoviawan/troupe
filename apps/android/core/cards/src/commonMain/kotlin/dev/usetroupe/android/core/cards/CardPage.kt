package dev.usetroupe.android.core.cards

/** Which list of components a program is written in. Some names are on both and draw differently. */
enum class CardList {
    /** The standard components: `Stack`, `Card`, `Table`, `Tabs`. */
    Report,

    /** The components of a small tool: `Col`, `Row`, `Input`, `Timer`. */
    Tool,
}

/**
 * A program with the reader's state in it, ready to draw. It is a function of its arguments (and of
 * the clock, when the program reads it), so keep one per program and view and open it again when
 * either changes. Opening may take some milliseconds: do it off the main thread.
 */
class CardPage internal constructor(
    val card: String,
    val program: String,
    val view: CardView,
    /** Whether the reply is written to its end. Until then no tool is asked and nothing is sent. */
    val whole: Boolean,
    val list: CardList,
    /** The component to draw, all its props worked out. Null when the program draws nothing. */
    val root: CardElement?,
    val problems: List<CardProblem>,
    /** The reads the card needs now. Call their tools and hand each answer to [CardView.answer]. */
    val needed: List<CardCall>,
    private val state: Map<String, CardValue>,
    private val defaults: Map<String, CardValue>,
) {
    /** Whether some of the card could not be drawn. Say so under a [whole] card. */
    val broken: Boolean get() = problems.any { !it.warning }

    /** What the program's `$name` holds. */
    fun state(name: String): CardValue = state[name] ?: CardValue.Null

    /** What the program's `$name` held before the reader changed it. */
    fun default(name: String): CardValue = defaults[name] ?: CardValue.Null

    /** [prop] of [element], read through its `$name` when it is bound to one. */
    fun value(element: CardElement, prop: String): CardValue = when (val value = element[prop]) {
        is CardValue.Bind -> state(value.name)
        null -> CardValue.Null
        else -> value
    }

    /** Whether a flag prop is set, read through its `$name` when it is bound to one. */
    fun flag(element: CardElement, prop: String): Boolean =
        value(element, prop).let { it == CardValue.Bool(true) || it == CardValue.Text("true") }

    /**
     * What names a widget's pick and value: the statement it was written as, which holds while the
     * reply still grows around it, else [place], its path in the tree (`0.2.1`).
     */
    fun widget(element: CardElement, place: String): String = element.statement ?: place

    /**
     * The control [element] draws at [place]: where the value of its [prop] is, and what that is
     * now. [form] is the [widget] of the form around it.
     */
    fun field(element: CardElement, prop: String, place: String, form: String? = null): CardField = TODO()

    /**
     * What a press on [element] runs, for [CardView.press]. Null when it can do nothing here now: a
     * step no card can do, or a message while the reply it would answer is still arriving.
     * [plainSends]: without an action the press sends [label].
     */
    fun run(element: CardElement, label: String, plainSends: Boolean): CardRun? = TODO()

    companion object {
        /** The longest program drawn as a card, in bytes. A longer one draws nothing. */
        const val MAX_PROGRAM: Int = 64 * 1024

        /**
         * Opens [program], the text inside an `openui` fence, for the card named [card] as [view]
         * left it. Any text gives a page: one that is not a program has no [root] and stays code.
         * [whole] is false while the reply is still arriving.
         */
        fun open(
            program: String,
            card: String,
            view: CardView = CardView(),
            whole: Boolean = true,
            world: CardWorld = CardWorld.Device,
        ): CardPage = TODO()
    }
}
