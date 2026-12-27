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
        /** The args by param name, once the library knows the call. */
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
