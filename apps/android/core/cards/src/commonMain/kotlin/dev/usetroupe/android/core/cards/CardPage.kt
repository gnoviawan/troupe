package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.forms.problemOf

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
    fun flag(element: CardElement, prop: String): Boolean = state.flag(element, prop)

    /**
     * What names a widget's pick and value: the statement it was written as, which holds while the
     * reply still grows around it, else [place], its path in the tree (`0.2.1`).
     */
    fun widget(element: CardElement, place: String): String = element.statement ?: place

    /**
     * The control [element] draws at [place]: where the value of its [prop] is, and what that is
     * now. [form] is the [widget] of the form around it.
     */
    fun field(element: CardElement, prop: String, place: String, form: String? = null): CardField {
        val held = element[prop] ?: CardValue.Null
        val slot = if (held is CardValue.Bind) CardSlot.State(held.name) else CardSlot.Own(widget(element, place))
        val entered = view.entered(slot)
        val now = if (slot is CardSlot.State) state(slot.name) else entered ?: held
        val value = if (now == CardValue.Null && entered == null) element["defaultValue"] ?: CardValue.Null else now
        // A box that is not ticked is false, and still empty to a rule that wants it.
        val problem = problemOf(if (value == CardValue.Bool(false)) CardValue.Null else value, element["rules"])
        val label = element.words("label")
        val said = said(value)
        val name = label.ifEmpty { element.words("name") }.ifEmpty { slot.name.trimStart('$') }
        // A message stays in the chat for good, so a secret is not in it.
        val shown = if (element.words("type") == "password") "(entered, not sent)" else said
        return CardField(
            slot = slot,
            value = value,
            label = label,
            problem = problem.takeIf { form != null && form in view.tried },
            entry = if (said.isEmpty()) null else CardEntry(name, shown),
            wrong = problem != null,
        )
    }

    /**
     * What a press on [element] runs, for [CardView.press]. Null when it can do nothing here now: a
     * step no card can do, or a message while the reply it would answer is still arriving.
     * [plainSends]: without an action the press sends [label]. [item] is the row or the card of a
     * list that was pressed, which goes with what the action sends.
     */
    fun run(element: CardElement, label: String, plainSends: Boolean, item: Map<String, CardValue>? = null): CardRun? {
        val plan = when (val action = element["action"] ?: CardValue.Null) {
            is CardPlan -> action
            is CardValue.Fields -> planOf(action, label) ?: return null
            CardValue.Null -> if (plainSends && label.isNotEmpty()) null else return null
            else -> return null
        }
        if (flag(element, "disabled") || plan?.canRun() == false || (!whole && plan.sends())) return null
        return CardRun(
            card = card,
            program = program,
            plan = if (item == null) plan else plan?.with(item),
            label = label,
            checks = element["checks"] != CardValue.Bool(false),
        )
    }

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
        ): CardPage {
            if (program.length > MAX_PROGRAM || program.encodeToByteArray().size > MAX_PROGRAM) {
                val problem = CardProblem("too-large", "The program is longer than a card may be")
                return CardPage(card, program, view, whole, CardList.Tool, null, listOf(problem), emptyList(), emptyMap(), emptyMap())
            }
            val opened = OpenCard.open(program, card, view, whole, world)
            val (root, problems) = opened.runtime.tree()
            return CardPage(
                card = card,
                program = program,
                view = view,
                whole = whole,
                list = opened.list,
                root = root,
                problems = opened.program.problems + problems,
                needed = opened.needed,
                state = opened.runtime.values,
                defaults = opened.program.state,
            )
        }
    }
}
