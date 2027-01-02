package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardProblem
import dev.usetroupe.android.core.cards.CardValue

/** `name = Query(tool, args, defaults, refreshSeconds?)`. */
internal class Query(
    val name: String,
    val tool: Node?,
    val args: Node?,
    val defaults: Node?,
    val refresh: Node?,
    /** The queries whose results its tool or args read. */
    val waitsFor: Set<String>,
)

/** `name = Mutation(tool, args)`. */
internal class Mutation(val name: String, val tool: Node?, val args: Node?)

/** A program read against one library (spec 2). */
internal class Program(
    val library: Library,
    val root: CardElement? = null,
    /** An entry that depends on the state: `root = $t ? A : B`. */
    val rootNode: Node? = null,
    /** The text ended inside a string or a bracket. */
    val incomplete: Boolean = false,
    val unresolved: List<String> = emptyList(),
    /** The statements that the entry does not reach. */
    val orphans: Set<String> = emptySet(),
    val problems: List<CardProblem> = emptyList(),
    /** How many problems there were, also those not kept. */
    val problemCount: Int = 0,
    /** The defaults of the `$name`s. */
    val state: Map<String, CardValue> = emptyMap(),
    val queries: Map<String, Query> = emptyMap(),
    val mutations: Map<String, Mutation> = emptyMap(),
    /** The queries that read each other's results. They never run. */
    val cycles: Set<String> = emptySet(),
    private val statements: Collection<Node> = emptyList(),
) {
    /** How many of the components the program calls the library has. */
    fun known(): Int {
        var count = 0
        for (node in statements) node.walk { if (it is Node.Call && !it.func && library.component(it.name) != null) count++ }
        return count
    }

    companion object {
        fun parse(text: String, library: Library): Program {
            val prepared = prepare(text)
            if (prepared.isEmpty()) return Program(library, incomplete = true)
            val closed = autoClose(prepared)
            // The later of two definitions wins, where the first one was.
            val statements = LinkedHashMap<String, Statement>()
            for (raw in split(tokenize(closed.text))) statements[raw.id] = Statement(raw.state, expression(raw.tokens))
            if (statements.isEmpty()) return Program(library, incomplete = closed.incomplete)
            return build(statements, closed.incomplete, library)
        }
    }
}

private class Statement(state: Boolean, val node: Node) {
    val kind: Kind = when {
        node is Node.Call && node.name == "Query" -> Kind.Query
        node is Node.Call && node.name == "Mutation" -> Kind.Mutation
        state -> Kind.State
        else -> Kind.Value
    }

    enum class Kind { Value, State, Query, Mutation }
}

/** A component of the library or an unknown one, by its name. */
private fun Node?.componentCall(): String? =
    (this as? Node.Call)?.takeUnless { it.func || isBuiltin(it.name) || isReserved(it.name) }?.name

private fun build(statements: Map<String, Statement>, incomplete: Boolean, library: Library): Program {
    val fallback = "root" !in statements
    val entry = if (!fallback) {
        "root"
    } else {
        statements.entries.firstOrNull { (_, statement) ->
            statement.kind == Statement.Kind.Value && library.root != null && statement.node.componentCall() == library.root
        }?.key
    }
    val nodes = statements.mapValues { it.value.node }
    val unreached = statements.filter { (name, statement) -> name != entry && statement.kind == Statement.Kind.Value }.keys.toMutableSet()
    val lowering = Lowering(nodes, library, incomplete, unreached)
    val report = lowering.report
    report.statement = entry
    var root: CardElement? = null
    var rootNode: Node? = null
    when (val value = entry?.let { lowering.value(nodes.getValue(it)) }) {
        is CardElement -> root = value.copy(statement = entry)
        is CardValue.Unresolved -> {
            var draws = false
            value.node.walk { if (it.componentCall() != null) draws = true }
            if (draws) rootNode = value.node
        }
        else -> {}
    }

    val state = LinkedHashMap<String, CardValue>()
    val queries = LinkedHashMap<String, Query>()
    val mutations = LinkedHashMap<String, Mutation>()
    val defaults = Eval(library, Defaults(state))
    for ((name, statement) in statements) {
        fun args() = report.within(name) { (statement.node as Node.Call).args.map { lowering.node(it) } }
        when (statement.kind) {
            Statement.Kind.State -> state[name] = defaults.default(lowering.value(statement.node))
            Statement.Kind.Query -> {
                val args = args()
                val reads = LinkedHashSet<String>()
                for (node in args.take(2)) node.walk { if (it is Node.Result && !it.mutation) reads += it.name }
                queries[name] = Query(name, args.getOrNull(0), args.getOrNull(1), args.getOrNull(2), args.getOrNull(3), reads)
            }
            Statement.Kind.Mutation -> args().let { mutations[name] = Mutation(name, it.getOrNull(0), it.getOrNull(1)) }
            Statement.Kind.Value -> {}
        }
    }
    val cycles = cycles(queries)
    for (cycle in cycles) {
        report.within(cycle.first()) {
            report.add(
                "query-cycle",
                "Queries ${cycle.joinToString(", ")} read each other's results, so none of them can run first. They do not run",
                "Query",
            )
        }
    }
    // A `$name` that is used and not declared is declared with null.
    for (statement in statements.values) {
        statement.node.walk { if (it is Node.State && it.name !in state) state[it.name] = CardValue.Null }
    }

    report.statement = entry
    val component = library.root.orEmpty()
    fun noRoot(message: String, warning: Boolean = false) =
        report.add("no-root", message, component, hint = "Start the program with root = …", warning = warning)
    val missing = if (component.isEmpty()) "No root statement" else "No root statement, and no statement calls the root component $component"
    when {
        entry == null -> noRoot(missing)
        root == null && rootNode == null && !leadsToComponent(entry, nodes) -> noRoot("root does not evaluate to a component")
        fallback && root == null -> noRoot(missing)
        fallback -> noRoot("No root statement. Rendering the first statement that calls the root component $component", warning = true)
    }
    return Program(
        library = library,
        root = root,
        rootNode = rootNode,
        incomplete = incomplete,
        unresolved = lowering.unresolved,
        orphans = if (entry == null) emptySet() else unreached,
        problems = report.problems + listOfNotNull(defaults.budget.cut),
        problemCount = report.count,
        state = state,
        queries = queries,
        mutations = mutations,
        cycles = cycles.flatten().toSet(),
        statements = nodes.values,
    )
}

/** Whether [name] is a component's call, by way of other names or not. */
private fun leadsToComponent(name: String, nodes: Map<String, Node>): Boolean {
    var node = nodes[name]
    val seen = HashSet<String>()
    while (node is Node.Ref && seen.add(node.name)) node = nodes[node.name]
    return node.componentCall() != null
}

/** Reads the defaults declared so far. No query has a result yet. */
private class Defaults(private val state: Map<String, CardValue>) : Host {
    override fun state(name: String): CardValue = state[name] ?: CardValue.Null

    override fun result(name: String): CardValue = CardValue.Null

    override fun function(name: String, args: Map<String, CardValue>, budget: Budget): CardValue = CardValue.Null
}

/** A `$name`'s default (spec 5.1): worked out once, with the built-ins and the defaults above it. */
private fun Eval.default(value: CardValue): CardValue = when (value) {
    is CardValue.Unresolved -> {
        var plain = true
        value.node.walk { node ->
            if (node is Node.Call && library.call(node.name)?.let { it.builtin && !it.action } != true) plain = false
        }
        if (plain) eval(value.node, draws = false) else CardValue.Null
    }
    is CardValue.Items -> budget.hold(CardValue.Items(value.items.map { default(it) }))
    is CardValue.Fields -> budget.hold(CardValue.Fields(value.fields.mapValues { default(it.value) }))
    else -> value
}

/**
 * The loops of queries that read each other's results, each in statement order. A hostile program
 * can have very many loops through the same few queries, so the search ends after some.
 */
private fun cycles(queries: Map<String, Query>): List<List<String>> {
    val order = queries.keys.withIndex().associate { it.value to it.index }
    val out = ArrayList<List<String>>()
    val done = HashSet<String>()
    for (start in queries.keys) {
        if (start in done) continue
        // Each entry is a query on the way here and what it still has to read.
        val path = LinkedHashMap<String, Iterator<String>>()
        path[start] = queries.getValue(start).waitsFor.iterator()
        val names = arrayListOf(start)
        while (names.isNotEmpty()) {
            val reads = path.getValue(names.last())
            if (!reads.hasNext()) {
                val left = names.removeAt(names.lastIndex)
                path -= left
                done += left
                continue
            }
            val next = reads.next()
            if (next in path) {
                if (out.size < MOST) out += names.subList(names.indexOf(next), names.size).sortedBy { order.getValue(it) }
            } else if (next in queries && next !in done) {
                path[next] = queries.getValue(next).waitsFor.iterator()
                names += next
            }
        }
    }
    return out
}
