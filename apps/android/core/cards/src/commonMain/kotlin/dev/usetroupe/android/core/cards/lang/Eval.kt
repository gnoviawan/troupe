package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardPlan
import dev.usetroupe.android.core.cards.CardProblem
import dev.usetroupe.android.core.cards.CardStep
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.isWhole
import dev.usetroupe.android.core.cards.weight

/** What the evaluator asks of the page it runs in. */
internal interface Host {
    /** A `$name`'s value, null when it has none. */
    fun state(name: String): CardValue

    /** A query's or a mutation's result by statement. */
    fun result(name: String): CardValue

    /** Runs one of the library's functions, whose args are checked. Throws a [CardFault] when it has no answer. */
    fun function(name: String, args: Map<String, CardValue>, budget: Budget): CardValue
}

/** Why a function has no answer. */
internal class CardFault(override val message: String) : Exception(message)

/** Works expressions out (spec 3, 6.3): a program's tree to components with plain props, an action to its steps. */
internal class Eval(val library: Library, private val host: Host, val budget: Budget = Budget()) {
    val problems = ArrayList<CardProblem>()
    private val locals = ArrayList<Pair<String, CardValue>>()

    /** What is being worked out, for a problem to name. */
    private var element: CardElement? = null
    private var prop = ""

    private fun report(message: String) {
        if (problems.size >= MOST) return
        val component = element?.name.orEmpty()
        problems += CardProblem(
            code = "runtime-error",
            message = "Evaluating prop \"$prop\" on $component failed: $message",
            source = CardProblem.Source.Runtime,
            statement = element?.statement,
            component = component.ifEmpty { null },
            hint = "Check the expression used for prop \"$prop\"",
        )
    }

    private fun resolve(name: String): CardValue = locals.lastOrNull { it.first == name }?.second ?: host.result(name)

    /** The program's tree, worked out. Null when it draws nothing. */
    fun root(program: Program): CardElement? {
        program.root?.let { return element(it) }
        val value = eval(program.rootNode ?: return null, draws = true)
        if (value is CardElement) return element(value)
        problems += CardProblem("no-root", "root does not evaluate to a component", CardProblem.Source.Runtime, statement = "root")
        return null
    }

    /** [draws]: a component's props are worked out as the tree's are, their `$name`s bound or read. */
    fun eval(node: Node, draws: Boolean): CardValue {
        if (!budget.step()) return CardValue.Null
        return budget.nested(CardValue.Null) { evalIn(node, draws) }
    }

    private fun evalIn(node: Node, draws: Boolean): CardValue = when (node) {
        Node.TooDeep, Node.Null, is Node.Missing -> CardValue.Null
        is Node.Str -> CardValue.Text(node.value)
        is Node.Num -> node.value
        is Node.Bool -> CardValue.Bool(node.value)
        is Node.Lit -> node.value
        is Node.State -> host.state(node.name)
        is Node.Ref -> resolve(node.name)
        is Node.Result -> resolve(node.name)
        is Node.Items -> budget.hold(CardValue.Items(node.items.map { eval(it, draws = false) }))
        is Node.Fields -> budget.hold(CardValue.Fields(node.entries.associate { it.name to eval(it.node, draws = false) }))
        is Node.Call -> call(node, draws)
        is Node.Bin -> binary(node)
        is Node.Not -> CardValue.Bool(!truthy(eval(node.value, draws = false)))
        is Node.Neg -> CardValue.Num(-toNumber(eval(node.value, draws = false)))
        is Node.Cond -> eval(if (truthy(eval(node.test, draws = false))) node.then else node.other, draws = false)
        is Node.Member -> eval(node.target, draws = false).let { if (budget.work(it.count)) member(it, node.field) else CardValue.Null }
        is Node.Index -> index(eval(node.target, draws = false), eval(node.index, draws = false))
        is Node.Assign -> CardValue.Bind(node.name)
    }

    private fun binary(node: Node.Bin): CardValue {
        val left = eval(node.left, draws = false)
        when (node.op) {
            Op.And -> return if (truthy(left)) eval(node.right, draws = false) else left
            Op.Or -> return if (truthy(left)) left else eval(node.right, draws = false)
            else -> {}
        }
        val right = eval(node.right, draws = false)
        if (node.op == Op.Eq || node.op == Op.Ne) {
            if (!budget.work(left.weight) || !budget.work(right.weight)) return CardValue.Null
            return CardValue.Bool(looseEquals(left, right) == (node.op == Op.Eq))
        }
        if (node.op == Op.Add && (left is CardValue.Text || right is CardValue.Text)) {
            return budget.hold(CardValue.Text(text(left) + text(right)))
        }
        val a = toNumber(left)
        val b = toNumber(right)
        return when (node.op) {
            Op.Add -> CardValue.Num(a + b)
            Op.Sub -> CardValue.Num(a - b)
            Op.Mul -> CardValue.Num(a * b)
            Op.Div -> CardValue.Num(if (b == 0.0) 0.0 else a / b)
            Op.Rem -> CardValue.Num(if (b == 0.0) 0.0 else a % b)
            Op.Gt -> CardValue.Bool(a > b)
            Op.Lt -> CardValue.Bool(a < b)
            Op.Ge -> CardValue.Bool(a >= b)
            else -> CardValue.Bool(a <= b)
        }
    }

    /** As text, with nothing for null. */
    private fun text(value: CardValue?): String =
        if (value == null || value == CardValue.Null || !budget.work(value.weight)) "" else jsText(value)

    /** The args of a built-in by name. */
    private fun args(call: Node.Call, params: List<Param>): Map<String, CardValue> {
        val named = call.named ?: params.zip(call.args) { param, arg -> Arg(param.name, arg) }
        return named.associate { it.name to eval(it.node, draws = false) }
    }

    private fun call(call: Node.Call, draws: Boolean): CardValue {
        val def = library.call(call.name)
        return when {
            def == null -> component(call, draws)
            def.builtin && def.action -> action(call, def)
            def.builtin && def.lazy -> each(call.args, draws)
            def.builtin -> budget.hold(builtin(def.name, args(call, def.params), budget))
            def.action -> custom(call, def)
            else -> function(call, def)
        }
    }

    private fun component(call: Node.Call, draws: Boolean): CardValue {
        val named = call.named ?: return CardValue.Null
        if (!budget.work(ELEMENT_WORK)) return CardValue.Null
        val component = library.component(call.name)
        val props = LinkedHashMap<String, CardValue>()
        for ((name, node) in named) {
            val value = when {
                node !is Node.State -> eval(node, draws)
                !draws -> CardValue.Unresolved(node)
                component?.byName?.get(name)?.bindable == true -> CardValue.Bind(node.name)
                else -> host.state(node.name)
            }
            props[name] = if (draws) drawn(value) else value
        }
        return CardElement(call.name, props, dynamic = true)
    }

    /** [value] with the components it is or lists worked out. */
    private fun drawn(value: CardValue): CardValue = when (value) {
        is CardElement -> element(value)
        is CardValue.Items ->
            if (value.items.any { it is CardElement }) {
                CardValue.Items(value.items.map { if (it is CardElement) element(it) else it })
            } else {
                value
            }
        else -> value
    }

    private fun function(call: Node.Call, def: CallDef): CardValue {
        val given = libraryArgs(call, def) ?: return CardValue.Null
        val args = checked(CardValue.Fields(given), def.paramsSchema, def.name, "") as? CardValue.Fields ?: return CardValue.Null
        if (!budget.work(FUNCTION_WORK)) return CardValue.Null
        val result = try {
            host.function(def.name, args.fields, budget)
        } catch (fault: CardFault) {
            budget.work(FAULT_WORK)
            report("@${def.name} threw: ${fault.message}")
            return CardValue.Null
        }
        return budget.hold(checked(result, def.returns, def.name, "/returns") ?: CardValue.Null)
    }

    /** An action of the library as one step. Any arg that is not valid leaves no step. */
    private fun custom(call: Node.Call, def: CallDef): CardValue {
        val given = libraryArgs(call, def) ?: return CardPlan(emptyList())
        val report = Report()
        val args = CardValue.Fields(given)
        val checked = def.paramsSchema?.let { check(args, it, def.name, "", library, report) } ?: Checked.Same
        tell(def.name, report)
        val params = if (checked is Checked.Changed) checked.value as CardValue.Fields else args
        return CardPlan(if (report.count > 0) emptyList() else listOf(CardStep.Custom(def.name, params.fields)))
    }

    /** Every arg by name. One that is null is left out, so that its default holds. Null when a required one is missing. */
    private fun libraryArgs(call: Node.Call, def: CallDef): Map<String, CardValue>? {
        val schema = def.paramsSchema
        val required = schema?.required.orEmpty()
        val args = args(call, def.params).filter { (name, value) -> value != CardValue.Null || name in required }
        val missing = required.any { (args[it] ?: CardValue.Null) == CardValue.Null && schema?.properties?.get(it)?.default == null }
        return args.takeUnless { missing }
    }

    /** [value] as [schema] takes it, or null when it does not. */
    private fun checked(value: CardValue, schema: Schema?, name: String, path: String): CardValue? {
        if (schema == null) return value
        val report = Report()
        val checked = check(value, schema, name, path, library, report)
        tell(name, report)
        return when (checked) {
            Checked.Same -> value
            is Checked.Changed -> checked.value
            Checked.Invalid -> null
        }
    }

    private fun tell(name: String, report: Report) {
        for (problem in report.problems) report("@$name: ${problem.message}")
    }

    /** A built-in action as a plan. One that is not whole is an empty plan. */
    private fun action(call: Node.Call, def: CallDef): CardValue {
        val step = when (call.name) {
            "Action" -> {
                val list = call.args.firstOrNull()?.let { eval(it, draws = false) }
                return CardPlan((list as? CardValue.Items)?.items.orEmpty().flatMap { (it as? CardPlan)?.steps.orEmpty() })
            }
            "ToAssistant" -> {
                val args = args(call, def.params)
                CardStep.ToAssistant(text(args["message"]), args["context"]?.takeUnless { it == CardValue.Null })
            }
            "OpenUrl" -> CardStep.OpenUrl(text(args(call, def.params)["url"]))
            "Run" -> (call.args.firstOrNull() as? Node.Result)?.let { CardStep.Run(it.name, it.mutation) }
            "Set" -> (call.args.firstOrNull() as? Node.State)?.let { target ->
                call.args.getOrNull(1)?.let { CardStep.Set(target.name, it) }
            }
            else -> CardStep.Reset(call.args.mapNotNull { (it as? Node.State)?.name }).takeIf { it.targets.isNotEmpty() }
        }
        return CardPlan(listOfNotNull(step))
    }

    /** `@Each(array, var, template)`: the item is put in the template first, so that an action in it keeps its own. */
    private fun each(args: List<Node>, draws: Boolean): CardValue {
        val none = CardValue.Items(emptyList())
        if (args.size < 3) return none
        val items = (eval(args[0], draws = false) as? CardValue.Items)?.items ?: return none
        val name = loopVariable(args[1]) ?: return none
        var size = 0
        args[2].walk { size++ }
        val out = ArrayList<CardValue>()
        for (item in items) {
            if (!budget.work(size)) break
            locals += name to item
            val value = eval(args[2].with(name, item), draws)
            locals.removeAt(locals.lastIndex)
            out += if (draws && value is CardElement) element(value) else value
        }
        return budget.hold(CardValue.Items(out))
    }

    /** [element] with its props worked out: a control's `$name` stays bound, the rest is plain. */
    fun element(element: CardElement): CardElement {
        if (!element.dynamic || !budget.step() || !budget.work(ELEMENT_WORK)) return element
        val component = library.component(element.name)
        val outer = this.element
        val outerProp = prop
        this.element = element
        val props = element.props.mapValues { (name, value) ->
            prop = name
            prop(value, component?.byName?.get(name)?.bindable == true)
        }
        this.element = outer
        prop = outerProp
        return element.copy(props = props)
    }

    private fun prop(value: CardValue, bindable: Boolean): CardValue = budget.nested(CardValue.Null) {
        when (value) {
            is CardValue.Bind -> if (bindable) value else host.state(value.name)
            is CardValue.Unresolved -> {
                val node = value.node
                if (bindable && node is Node.State) {
                    CardValue.Bind(node.name)
                } else {
                    when (val result = eval(node, draws = true)) {
                        is CardValue.Bind -> if (bindable) result else host.state(result.name)
                        else -> drawn(result)
                    }
                }
            }
            is CardValue.Items -> if (settled(value)) value else CardValue.Items(value.items.map { prop(it, bindable) })
            is CardElement -> element(value)
            is CardValue.Fields -> if (settled(value)) value else CardValue.Fields(value.fields.mapValues { prop(it.value, bindable) })
            else -> value
        }
    }

    /** Whether nothing in the value is left to work out, as in most data. */
    private fun settled(value: CardValue): Boolean = !budget.work(value.weight / 4) || value.plain()
}

/** What any call of a function costs of the budget, and what one without an answer costs on top. */
private const val FUNCTION_WORK = 10
private const val FAULT_WORK = 500

private val CardValue.count: Int get() = (this as? CardValue.Items)?.items?.size ?: 1

private fun CardValue.plain(): Boolean = when (this) {
    is CardValue.Items -> items.all { it.plain() }
    is CardValue.Fields -> fields.values.all { it.plain() }
    is CardElement, is CardValue.Unresolved, is CardValue.Bind -> false
    else -> true
}

/** `value[key]` as JavaScript reads it, null when it has none. */
private fun property(value: CardValue, key: String): CardValue = when (value) {
    is CardValue.Fields -> value[key] ?: CardValue.Null
    is CardValue.Items ->
        if (key == "length") CardValue.Num(value.items.size.toDouble()) else placeOf(key)?.let { value.items.getOrNull(it) } ?: CardValue.Null
    is CardValue.Text -> if (key == "length") {
        CardValue.Num(value.value.length.toDouble())
    } else {
        placeOf(key)?.let { value.value.getOrNull(it) }?.let { CardValue.Text(wellFormed(it.toString())) } ?: CardValue.Null
    }
    else -> CardValue.Null
}

/** `a.b` (spec 3.3): on a list, the field of every item. */
private fun member(value: CardValue, field: String): CardValue =
    if (value is CardValue.Items && field != "length") {
        CardValue.Items(value.items.map { property(it, field) })
    } else {
        property(value, field)
    }

/** `a[i]`: a list by number, an object by name. */
private fun index(value: CardValue, at: CardValue): CardValue = when {
    value == CardValue.Null || at == CardValue.Null -> CardValue.Null
    value is CardValue.Items -> {
        val place = toNumber(at)
        if (place >= 0.0 && place.isWhole() && place < value.items.size) value.items[place.toInt()] else CardValue.Null
    }
    // No name is a list or an object, so only a word or a number is looked up.
    at is CardValue.Text || at is CardValue.Num || at is CardValue.Bool -> property(value, jsText(at))
    else -> CardValue.Null
}

/** This node with [value] in place of the loop variable [name]. */
private fun Node.with(name: String, value: CardValue): Node = when (this) {
    is Node.Ref -> if (this.name == name) Node.of(value) else this
    is Node.Member -> when (val inner = target.with(name, value)) {
        is Node.Lit -> (inner.value as? CardValue.Fields)?.get(field)?.let { Node.of(it) } ?: Node.Member(inner, field)
        is Node.Fields -> inner.entries.firstOrNull { it.name == field }?.node ?: Node.Member(inner, field)
        else -> Node.Member(inner, field)
    }
    is Node.Index -> Node.Index(target.with(name, value), index.with(name, value))
    is Node.Bin -> Node.Bin(op, left.with(name, value), right.with(name, value))
    is Node.Not -> Node.Not(this.value.with(name, value))
    is Node.Neg -> Node.Neg(this.value.with(name, value))
    is Node.Cond -> Node.Cond(test.with(name, value), then.with(name, value), other.with(name, value))
    is Node.Items -> Node.Items(items.map { it.with(name, value) })
    is Node.Fields -> Node.Fields(entries.map { Arg(it.name, it.node.with(name, value)) })
    is Node.Call -> copy(args = args.map { it.with(name, value) }, named = named?.map { Arg(it.name, it.node.with(name, value)) })
    is Node.Assign -> Node.Assign(this.name, this.value.with(name, value))
    else -> this
}
