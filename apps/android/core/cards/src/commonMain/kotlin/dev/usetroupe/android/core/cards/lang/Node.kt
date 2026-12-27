package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardValue
import kotlinx.serialization.Serializable

/** An expression as written (spec 1.5). After lowering its references are resolved. */
@Serializable
internal sealed interface Node {
    /** A component, a built-in, a function, an action, `Query` or `Mutation`. */
    @Serializable
    data class Call(
        val name: String,
        val args: List<Node>,
        /** The args by param name, once the library knows the call. Then [args] is empty. */
        val named: List<Arg>? = null,
        /** Written with `@` and not a built-in: one of the library's functions or actions. */
        val func: Boolean = false,
    ) : Node

    @Serializable
    data class Str(val value: String) : Node

    @Serializable
    data class Num(val value: CardValue.Num) : Node

    @Serializable
    data class Bool(val value: Boolean) : Node

    @Serializable
    data object Null : Node

    @Serializable
    data class Items(val items: List<Node>) : Node

    @Serializable
    data class Fields(val entries: List<Arg>) : Node

    /** A statement by name. */
    @Serializable
    data class Ref(val name: String) : Node

    /** A reference that did not resolve. */
    @Serializable
    data class Missing(val name: String) : Node

    /** `$name`. */
    @Serializable
    data class State(val name: String) : Node

    /** The result of a query or a mutation. */
    @Serializable
    data class Result(val name: String, val mutation: Boolean) : Node

    @Serializable
    data class Bin(val op: Op, val left: Node, val right: Node) : Node

    @Serializable
    data class Not(val value: Node) : Node

    @Serializable
    data class Neg(val value: Node) : Node

    @Serializable
    data class Cond(val test: Node, val then: Node, val other: Node) : Node

    @Serializable
    data class Member(val target: Node, val field: String) : Node

    @Serializable
    data class Index(val target: Node, val index: Node) : Node

    /** `$name = value` inside an expression. */
    @Serializable
    data class Assign(val name: String, val value: Node) : Node

    /** A value put in place of a loop variable. */
    @Serializable
    data class Lit(val value: CardValue) : Node

    /** Nesting that was cut off at the depth limit. */
    @Serializable
    data object TooDeep : Node

    companion object
}

@Serializable
internal data class Arg(val name: String, val node: Node)

internal enum class Op(val precedence: Int) {
    Or(2),
    And(3),
    Eq(4),
    Ne(4),
    Gt(5),
    Lt(5),
    Ge(5),
    Le(5),
    Add(6),
    Sub(6),
    Mul(7),
    Div(7),
    Rem(7),
}

/** Calls [visit] with this node and every node in it. A value in a [Node.Lit] is no node. */
internal fun Node.walk(visit: (Node) -> Unit) {
    visit(this)
    when (this) {
        is Node.Call -> {
            for (arg in args) arg.walk(visit)
            if (named != null) for (arg in named) arg.node.walk(visit)
        }
        is Node.Items -> for (item in items) item.walk(visit)
        is Node.Fields -> for (entry in entries) entry.node.walk(visit)
        is Node.Bin -> {
            left.walk(visit)
            right.walk(visit)
        }
        is Node.Not -> value.walk(visit)
        is Node.Neg -> value.walk(visit)
        is Node.Cond -> {
            test.walk(visit)
            then.walk(visit)
            other.walk(visit)
        }
        is Node.Member -> target.walk(visit)
        is Node.Index -> {
            target.walk(visit)
            index.walk(visit)
        }
        is Node.Assign -> value.walk(visit)
        else -> {}
    }
}

/** This node with [change] made to each node right inside it, in order. */
internal fun Node.mapped(change: (Node) -> Node): Node = when (this) {
    is Node.Call -> copy(args = nodes(args, change), named = named?.let { args(it, change) })
    is Node.Items -> Node.Items(nodes(items, change))
    is Node.Fields -> Node.Fields(args(entries, change))
    is Node.Bin -> Node.Bin(op, change(left), change(right))
    is Node.Not -> Node.Not(change(value))
    is Node.Neg -> Node.Neg(change(value))
    is Node.Cond -> Node.Cond(change(test), change(then), change(other))
    is Node.Member -> Node.Member(change(target), field)
    is Node.Index -> Node.Index(change(target), change(index))
    is Node.Assign -> Node.Assign(name, change(value))
    else -> this
}

private fun nodes(nodes: List<Node>, change: (Node) -> Node): List<Node> = nodes.map { change(it) }

private fun args(args: List<Arg>, change: (Node) -> Node): List<Arg> = args.map { Arg(it.name, change(it.node)) }

/** The node that gives [value]. */
internal fun Node.Companion.of(value: CardValue): Node = when (value) {
    CardValue.Null -> Node.Null
    is CardValue.Text -> Node.Str(value.value)
    is CardValue.Num -> Node.Num(value)
    is CardValue.Bool -> Node.Bool(value.value)
    is CardValue.Unresolved -> value.node
    else -> Node.Lit(value)
}
