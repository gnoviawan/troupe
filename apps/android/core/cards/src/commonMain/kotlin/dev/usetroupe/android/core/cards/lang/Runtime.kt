package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardProblem
import dev.usetroupe.android.core.cards.CardStep
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.CardWrite
import dev.usetroupe.android.core.cards.weight
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/** A call that a statement needs: of a query to read, or of a mutation that a press runs. */
internal data class Fetch(val statement: String, val tool: String, val args: JsonElement)

/** What running some steps came to. */
internal class Ran(
    /** The steps that are for the app, in order. */
    val asks: List<CardStep>,
    /** The queries to read again. */
    val again: Set<String>,
    /** The mutation that ran last, and the steps that wait for it. */
    val call: Fetch?,
    val rest: List<CardStep>,
)

/**
 * A running program (spec 5, 6): its state, what its queries and mutations gave, and the steps of a
 * press. One lives for one opening of a card.
 *
 * [kept] is what the reader changed, and [saved] what was read before, by statement.
 */
internal class Runtime(
    private val program: Program,
    private val functions: (String, Map<String, CardValue>, Budget) -> CardValue,
    private val kept: Map<String, CardValue> = emptyMap(),
    private val saved: Map<String, CardValue> = emptyMap(),
    private val writes: Map<String, CardWrite> = emptyMap(),
) : Host {
    private val state = LinkedHashMap(program.state + kept)

    /** The `$name`s that no longer hold their default. */
    private val changed = LinkedHashSet(kept.keys)
    private val asked = HashMap<String, Fetch>()
    private val results = HashMap<String, CardValue>()

    /** The work that reading and pressing may do. Drawing has its own. */
    private val reading = Budget()
    private var budget = reading

    val values: Map<String, CardValue> get() = state

    /** What the reader changed, to keep with the card. */
    fun changed(): Map<String, CardValue> = state.filterKeys { it in changed }

    override fun state(name: String): CardValue = state[name] ?: CardValue.Null

    override fun result(name: String): CardValue {
        results[name]?.let { return it }
        val query = program.queries[name]
        return if (query != null) saved[name] ?: default(query) else written(name)
    }

    /** What [query] shows before its answer. That may read another query, or itself. */
    private fun default(query: Query): CardValue =
        budget.nested(CardValue.Null) { if (query.defaults == null) CardValue.Null else eval(query.defaults) }

    private fun written(name: String): CardValue {
        if (name !in program.mutations) return CardValue.Null
        val write = writes[name]
        val status = when (write) {
            null -> "idle"
            CardWrite.Runs -> "loading"
            is CardWrite.Done -> "success"
            is CardWrite.Failed -> "error"
        }
        return CardValue.Fields(
            mapOf(
                "status" to CardValue.Text(status),
                "data" to ((write as? CardWrite.Done)?.value ?: CardValue.Null),
                "error" to ((write as? CardWrite.Failed)?.let { CardValue.Text(it.why) } ?: CardValue.Null),
            ),
        )
    }

    override fun function(name: String, args: Map<String, CardValue>, budget: Budget): CardValue = functions(name, args, budget)

    private fun eval(node: Node): CardValue = Eval(program.library, this, budget).eval(node, draws = false)

    /** Whether the program is over what one card may work out. Nothing it wants of a tool is then sure. */
    private val spent: Boolean get() = budget.spent

    /** The reads that the program needs and did not ask for: those that are new, or whose tool or args changed. */
    fun reads(again: Set<String> = emptySet()): List<Fetch> {
        val out = ArrayList<Fetch>()
        for (query in program.queries.values) {
            if (query.name in program.cycles || query.waitsFor.any { it in program.cycles || it !in results }) continue
            val fetch = fetch(query.name, query.tool, query.args) ?: continue
            if (asked[query.name] == fetch && query.name !in again) continue
            asked[query.name] = fetch
            out += fetch
        }
        return out
    }

    private fun fetch(statement: String, tool: Node?, args: Node?): Fetch? {
        val name = tool?.let { eval(it) }?.takeUnless { it == CardValue.Null }?.let(::jsText) ?: return null
        val given = args?.let { eval(it) }
        // Four to one: the args are written out for the call.
        if (given != null) budget.work((given.weight * 4L).coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
        return if (spent) null else Fetch(statement, name, given?.toJson() ?: JsonObject(emptyMap()))
    }

    /** Takes the answer to [read]. The reads that need it, or nothing when the program asks something else by now. */
    fun deliver(read: Fetch, value: CardValue): List<Fetch> {
        if (asked[read.statement] != read) return emptyList()
        results[read.statement] = value
        return reads()
    }

    /** After how many seconds the program wants [statement] read again. Null when it does not. */
    fun refresh(statement: String): Double? =
        program.queries[statement]?.refresh?.let { toNumber(eval(it)) }?.takeIf { it > 0.0 }

    fun write(name: String, value: CardValue) {
        state[name] = value
        changed += name
    }

    /** Runs [steps] up to the first mutation, whose answer the others wait for. */
    fun run(steps: List<CardStep>): Ran {
        val asks = ArrayList<CardStep>()
        val again = LinkedHashSet<String>()
        steps.forEachIndexed { at, step ->
            when (step) {
                is CardStep.Run -> if (step.mutation) {
                    val mutation = program.mutations[step.statement]?.takeUnless { writes[step.statement] is CardWrite.Runs }
                    val call = mutation?.let { fetch(it.name, it.tool ?: Node.Null, it.args) }
                    return Ran(asks, again, call, if (call == null) emptyList() else steps.drop(at + 1))
                } else {
                    again += step.statement
                }
                is CardStep.Set -> {
                    val value = eval(step.value)
                    if (spent) return Ran(asks, again, null, emptyList())
                    write(step.target, value)
                }
                is CardStep.Reset -> for (name in step.targets) {
                    state[name] = program.state[name] ?: CardValue.Null
                    changed -= name
                }
                is CardStep.ToAssistant, is CardStep.OpenUrl, is CardStep.Custom -> asks += step
            }
        }
        return Ran(asks, again, null, emptyList())
    }

    /** The tree to draw with the state and the results it has now, and what went wrong. */
    fun tree(): Pair<CardElement?, List<CardProblem>> {
        budget = Budget()
        val eval = Eval(program.library, this, budget)
        val root = eval.root(program)
        val problems = eval.problems + listOfNotNull(reading.cut, budget.cut).distinct()
        budget = reading
        return root to problems
    }
}
