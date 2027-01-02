package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.functions.callFunction
import dev.usetroupe.android.core.cards.lang.Library
import dev.usetroupe.android.core.cards.lang.Program
import dev.usetroupe.android.core.cards.lang.Runtime

/** No program needs more reads to settle than this. */
private const val MAX_READS = 256

/** A card's program, read and brought to where the reader and its tools left it. */
internal class OpenCard(val program: Program, val list: CardList, val runtime: Runtime, val needed: List<CardCall>) {
    class Showing(val dialog: Boolean, val notices: Set<String>)

    /** Whether a `Modal` is open, and the `$name`s that show a `Callout`, which hides itself. */
    fun showing(): Showing {
        var dialog = false
        val notices = LinkedHashSet<String>()
        fun walk(value: CardValue) {
            if (value is CardValue.Items) value.items.forEach(::walk)
            if (value !is CardElement) return
            if (value.name == "Modal" && runtime.values.flag(value, "open")) dialog = true
            val shows = value["visible"]
            if (value.name == "Callout" && shows is CardValue.Bind && runtime.values.flag(value, "visible")) notices += shows.name
            value.props.values.forEach(::walk)
        }
        runtime.tree().first?.let(::walk)
        return Showing(dialog, notices)
    }

    companion object {
        /** [whole] is false while the reply is still arriving. Nothing is read until it is. */
        fun open(text: String, card: String, view: CardView, whole: Boolean, world: CardWorld): OpenCard {
            val (list, program) = read(text)
            val calls = view.calls
            val runtime = Runtime(
                program = program,
                functions = { name, args, budget -> callFunction(world, name, args, budget) },
                kept = view.state,
                saved = calls.reads.mapValues { it.value.value },
                writes = calls.writes,
            )
            val needed = ArrayList<CardCall>()
            val queue = ArrayDeque(if (whole) runtime.reads() else emptyList())
            var left = MAX_READS
            while (queue.isNotEmpty() && left-- > 0) {
                val fetch = queue.removeFirst()
                val call = CardCall(card, text, fetch.statement, fetch.tool, fetch.args, mutation = false)
                val read = calls.reads[call.statement]?.takeIf { it.call.same(call) }
                if (read != null) queue += runtime.deliver(fetch, read.value)
                if (read == null || call.statement in calls.stale) needed += call
            }
            // One that waits for the reader, or failed, is not asked again until its question changes.
            needed.removeAll { call -> calls.held[call.statement]?.call?.same(call) == true }
            return OpenCard(program, list, runtime, needed)
        }

        /**
         * Some names are on both lists, so the list that knows more of the program's names reads it,
         * or the one it breaks less.
         */
        private fun read(text: String): Pair<CardList, Program> {
            val tool = Program.parse(text, Library.of(CardList.Tool))
            if (tool.problemCount == 0) return CardList.Tool to tool
            val report = Program.parse(text, Library.of(CardList.Report))
            val better = compareValuesBy(report, tool, { it.known() }, { -it.problemCount }) > 0
            return if (better) CardList.Report to report else CardList.Tool to tool
        }
    }
}

/** Whether a flag prop is set, read through its `$name` when it is bound to one. */
internal fun Map<String, CardValue>.flag(element: CardElement, prop: String): Boolean {
    val held = element[prop]
    val value = if (held is CardValue.Bind) this[held.name] else held
    return value == CardValue.Bool(true) || value == CardValue.Text("true")
}
