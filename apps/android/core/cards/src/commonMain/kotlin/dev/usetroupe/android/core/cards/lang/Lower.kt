package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue

/**
 * How deep a program may nest, references followed. The deepest known sample comes to about 50. The
 * steps of the recursion are small functions, because a native debug build gives each call room for
 * all its branches, and a phone's thread may have only 512 KB.
 */
private const val MAX_DEPTH = 100

/** How many nodes one program may come to, references followed: each use counts. */
private const val MAX_SIZE = 200_000

/**
 * Lowers the statements against the library, in one pass: references resolved and cycles found,
 * args named and checked, literals turned into values. What needs the program's state stays a [Node].
 */
internal class Lowering(
    private val statements: Map<String, Node>,
    private val library: Library,
    partial: Boolean,
    /** The statements that nothing reached from the entry yet. */
    val unreached: MutableSet<String>,
) {
    val report = Report(partial)
    val unresolved = ArrayList<String>()
    private val visiting = HashSet<String>()

    /** A statement that is used many times is lowered once, with the size it came to. */
    private val values = HashMap<String, Lowered<CardValue>>()
    private val nodes = HashMap<String, Lowered<Node>>()
    private var depth = 0
    private var size = 0
    private var cut = false

    private class Lowered<T>(val to: T, val size: Int)

    private fun tooDeep() = cutOff("too-deep", TOO_DEEP, "Name parts as their own statements and keep nesting shallow")

    private fun cutOff(code: String, message: String, hint: String) {
        if (cut) return
        cut = true
        report.add(code, message, component = "", hint = hint)
    }

    /** Counts a node. False when that is past a limit. */
    private fun enter(cost: Int): Boolean {
        size += cost
        if (size > MAX_SIZE) {
            size = MAX_SIZE
            cutOff("too-large", "The page grew too large to build; the rest is left out", "Use fewer repeated references and smaller lists")
            return false
        }
        if (depth >= MAX_DEPTH) {
            tooDeep()
            return false
        }
        return true
    }

    private inline fun <T> resolve(
        name: String,
        done: MutableMap<String, Lowered<T>>,
        missing: T,
        cutOff: T,
        result: (Node.Result) -> T,
        lower: (Node) -> T,
    ): T {
        val target = statements[name]
        if (target == null || name in visiting) {
            unresolved += name
            return missing
        }
        unreached -= name
        if (target is Node.Call && isReserved(target.name)) return result(Node.Result(name, target.name == "Mutation"))
        done[name]?.let { return if (enter(it.size)) it.to else cutOff }
        visiting += name
        val before = unresolved.size
        val sizeBefore = size
        val out = report.within(name) { lower(target) }
        if (unresolved.size == before && !cut) done[name] = Lowered(out, size - sizeBefore)
        visiting -= name
        return out
    }

    private fun known(name: String): Boolean = library.call(name) != null || isReserved(name)

    /** The args of a library function or action by name, the literal ones checked. Null when the call is invalid. */
    private fun named(def: CallDef, args: List<Node>): List<Arg>? {
        val name = def.name
        val before = report.count
        if (args.size > def.params.size) excess(name, def.params.size, args.size)
        var invalid = false
        val out = ArrayList<Arg>()
        def.params.forEachIndexed { at, param ->
            val arg = args.getOrNull(at)
            val literal = if (arg == null) CardValue.Null else arg.literal()
            if (literal == null) {
                out += Arg(param.name, arg!!)
                return@forEachIndexed
            }
            val default = param.schema?.default
            if (literal == CardValue.Null) {
                if (arg != null) out += Arg(param.name, arg)
                if (param.required && default == null) {
                    missing(name, param, def.signature, given = arg != null)
                    invalid = true
                }
                return@forEachIndexed
            }
            val schema = param.schema
            when (val checked = schema?.let { check(literal, it, name, "/${param.name}", library, report) } ?: Checked.Same) {
                Checked.Same -> out += Arg(param.name, arg!!)
                is Checked.Changed -> out += Arg(param.name, Node.of(checked.value))
                Checked.Invalid -> when (val other = instead(param.required, default)) {
                    is Instead.Value -> out += Arg(param.name, Node.of(other.value))
                    Instead.Nothing -> {}
                    Instead.Refused -> invalid = true
                }
            }
        }
        // An action never runs with a value the agent did not write.
        return out.takeUnless { invalid || (def.action && report.count > before) }
    }

    private fun excess(name: String, declared: Int, got: Int) =
        report.add("excess-args", "$name takes $declared arg(s), got $got (${got - declared} excess dropped)", name)

    private fun missing(name: String, param: Param, signature: String, given: Boolean) = if (given) {
        report.add("null-required", "required field \"/${param.name}\" cannot be null", name, "/${param.name}", signature)
    } else {
        report.add("missing-required", "missing required field \"/${param.name}\"", name, "/${param.name}", signature)
    }

    private fun unknownFunction(name: String) =
        report.add("unknown-function", "Unknown function \"@$name\": not a built-in or action. The call evaluates to null", name)

    private fun unknownComponent(name: String) =
        report.add("unknown-component", "Unknown component \"$name\": not in the library", name, hint = library.available)

    private fun call(call: Node.Call, scoped: Set<String>): Node {
        each(call, scoped)?.let { return it }
        return named(call, nodes(call.args, scoped))
    }

    private fun named(call: Node.Call, args: List<Node>): Node {
        val def = library.call(call.name)
        if (def == null || def.lazy) return call.copy(args = args)
        val named = if (def.builtin) def.params.zip(args) { param, arg -> Arg(param.name, arg) } else named(def, args)
        return when {
            named != null -> call.copy(args = emptyList(), named = named)
            // An invalid action is an empty plan.
            def.action -> Node.Call("Action", listOf(Node.Items(emptyList())))
            else -> Node.Null
        }
    }

    /** `@Each(array, var, template)`: the loop variable is known inside its template. */
    private fun each(call: Node.Call, scoped: Set<String>): Node? {
        if (call.name != "Each" || call.args.size < 3) return null
        val inner = scoped + (loopVariable(call.args[1]) ?: return null)
        val args = ArrayList<Node>()
        for ((at, arg) in call.args.withIndex()) args += if (at == 1) arg else node(arg, inner)
        return call.copy(args = args)
    }

    private fun nodes(list: List<Node>, scoped: Set<String>): List<Node> {
        val out = ArrayList<Node>(list.size)
        for (item in list) out += node(item, scoped)
        return out
    }

    /** What the evaluator reads: references resolved and args named. */
    fun node(node: Node, scoped: Set<String> = emptySet()): Node {
        if (!enter(1)) return Node.Null
        depth++
        return nodeIn(node, scoped).also { depth-- }
    }

    private fun nodeIn(node: Node, scoped: Set<String>): Node = when (node) {
        Node.TooDeep -> {
            tooDeep()
            Node.Null
        }
        is Node.Ref -> if (node.name in scoped) node else nodeOf(node.name)
        is Node.Call -> when {
            known(node.name) -> call(node, scoped)
            node.func -> {
                unknownFunction(node.name)
                Node.Null
            }
            else -> drawing(node, nodes(node.args, scoped))
        }
        else -> node.mapped { node(it, scoped) }
    }

    private fun nodeOf(name: String): Node =
        resolve(name, nodes, missing = Node.Missing(name), cutOff = Node.Null, result = { it }) { node(it) }

    /** A component's call inside an expression, its [args] lowered. */
    private fun drawing(call: Node.Call, args: List<Node>): Node {
        val def = library.component(call.name)
        if (def != null) return call.copy(args = emptyList(), named = def.params.zip(args) { param, arg -> Arg(param.name, arg) })
        unknownComponent(call.name)
        return call.copy(args = args)
    }

    /** A value: components built and checked, literals plain, the rest left for the evaluator. */
    fun value(node: Node): CardValue {
        if (!enter(1)) return CardValue.Null
        depth++
        return valueIn(node).also { depth-- }
    }

    private fun valueIn(node: Node): CardValue = when (node) {
        Node.TooDeep -> {
            tooDeep()
            CardValue.Null
        }
        is Node.Ref -> valueOf(node.name).let { if (it is CardElement) it.copy(statement = node.name) else it }
        is Node.Str -> CardValue.Text(node.value)
        is Node.Num -> node.value
        is Node.Bool -> CardValue.Bool(node.value)
        Node.Null, is Node.Missing -> CardValue.Null
        is Node.Lit -> node.value
        is Node.Items -> items(node.items)
        is Node.Fields -> fields(node.entries)
        is Node.Call -> component(node)
        else -> CardValue.Unresolved(node(node))
    }

    private fun valueOf(name: String): CardValue =
        resolve(name, values, missing = CardValue.Null, cutOff = CardValue.Null, result = { CardValue.Unresolved(it) }) { value(it) }

    private fun items(items: List<Node>): CardValue {
        val out = ArrayList<CardValue>(items.size)
        for (item in items) {
            val value = value(item)
            // A component that was dropped, or a reference that did not resolve, leaves no hole.
            if (value != CardValue.Null || (item !is Node.Call && item !is Node.Ref)) out += value
        }
        return CardValue.Items(out)
    }

    private fun fields(entries: List<Arg>): CardValue {
        val out = LinkedHashMap<String, CardValue>()
        for (entry in entries) out[entry.name] = value(entry.node)
        return CardValue.Fields(out)
    }

    private fun component(call: Node.Call): CardValue {
        val name = call.name
        if (isReserved(name)) {
            report.add(
                "inline-reserved",
                "$name() must be a statement of its own (name = $name(…)), not used inline as a value",
                name,
            )
            return CardValue.Null
        }
        if (known(name)) return CardValue.Unresolved(call(call, emptySet()))
        val def = library.component(name)
        if (call.func || def == null) {
            if (call.func) unknownFunction(name) else unknownComponent(name)
            return CardValue.Null
        }
        val props = LinkedHashMap<String, CardValue>()
        var refused = false
        for (at in 0 until minOf(def.params.size, call.args.size)) {
            if (!put(props, name, def.params[at], value(call.args[at]))) refused = true
        }
        return built(call, def, props, refused)
    }

    /** Checks [value] and puts it, or what stands in for it, in [props]. False when the component cannot be without it. */
    private fun put(props: MutableMap<String, CardValue>, name: String, param: Param, value: CardValue): Boolean {
        val schema = param.schema
        when (val checked = schema?.let { check(value, it, name, "/${param.name}", library, report) } ?: Checked.Same) {
            Checked.Same -> props[param.name] = value
            is Checked.Changed -> props[param.name] = checked.value
            Checked.Invalid -> when (val other = instead(param.required, schema?.default)) {
                is Instead.Value -> props[param.name] = other.value
                Instead.Nothing -> {}
                Instead.Refused -> {
                    props[param.name] = value
                    return false
                }
            }
        }
        return true
    }

    private fun built(call: Node.Call, def: Component, props: MutableMap<String, CardValue>, invalid: Boolean): CardValue {
        val name = call.name
        var refused = invalid
        if (call.args.size > def.params.size) excess(name, def.params.size, call.args.size)
        for (param in def.params) {
            if (!param.required || (props[param.name] ?: CardValue.Null) != CardValue.Null) continue
            val default = param.schema?.default
            if (default != null) {
                props[param.name] = default
            } else {
                missing(name, param, def.signature, given = param.name in props)
                refused = true
            }
        }
        if (refused) return CardValue.Null
        return CardElement(name, props, partial = report.partial, dynamic = props.values.any { it.waits() })
    }
}

internal const val TOO_DEEP = "Nested too deeply; the rest of it is left out"

/** Whether some of the value is still to be worked out. */
private fun CardValue.waits(): Boolean = when (this) {
    is CardValue.Unresolved -> true
    is CardValue.Items -> items.any { it.waits() }
    is CardElement -> dynamic
    // `{steps: […]}` is worked out too, so that data cannot pose as an action.
    is CardValue.Fields -> fields["steps"] is CardValue.Items || fields.values.any { it.waits() }
    else -> false
}

/** The name of an `@Each`'s second arg. */
internal fun loopVariable(node: Node): String? = when (node) {
    is Node.Ref -> node.name
    is Node.Str -> node.value
    else -> null
}

/** The value of a literal, or of a list or an object of them. */
private fun Node.literal(): CardValue? {
    return when (this) {
        is Node.Str -> CardValue.Text(value)
        is Node.Num -> value
        is Node.Bool -> CardValue.Bool(value)
        Node.Null -> CardValue.Null
        is Node.Items -> CardValue.Items(items.map { it.literal() ?: return null })
        is Node.Fields -> CardValue.Fields(entries.associate { it.name to (it.node.literal() ?: return null) })
        else -> null
    }
}
