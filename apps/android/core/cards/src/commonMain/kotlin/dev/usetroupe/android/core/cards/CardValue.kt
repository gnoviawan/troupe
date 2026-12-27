package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.lang.Node
import dev.usetroupe.android.core.cards.lang.jsNumberText
import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlin.math.abs
import kotlin.math.truncate

/** What a prop, a `$name` or a tool's answer holds. */
@Serializable
sealed interface CardValue {
    @Serializable
    @SerialName("null")
    data object Null : CardValue

    @Serializable
    @SerialName("bool")
    data class Bool(val value: Boolean) : CardValue

    /** Zero equals minus zero, and not-a-number equals itself, so equal cards compare equal. */
    @Serializable
    @SerialName("num")
    class Num(@Serializable(NumberSerializer::class) val value: Double) : CardValue {
        override fun equals(other: Any?): Boolean =
            other is Num && (value == other.value || (value.isNaN() && other.value.isNaN()))

        override fun hashCode(): Int = (value + 0.0).hashCode()

        override fun toString(): String = "Num($value)"
    }

    @Serializable
    @SerialName("text")
    data class Text(val value: String) : CardValue

    @Serializable
    @SerialName("list")
    data class Items(val items: List<CardValue>) : CardValue {
        @Transient
        internal val levels: Int = 1 + depthOf(items)

        @Transient
        internal val size: Int = weightOf(items)
    }

    /** An object. Its fields keep the order they were written in. */
    @Serializable
    @SerialName("map")
    data class Fields(val fields: Map<String, CardValue>) : CardValue {
        operator fun get(name: String): CardValue? = fields[name]

        @Transient
        internal val levels: Int = 1 + depthOf(fields.values)

        @Transient
        internal val size: Int = weightOf(fields.values)
    }

    /** A prop that reads and writes the program's `$name`. [CardPage.state] has its value. */
    @Serializable
    @SerialName("bind")
    data class Bind(val name: String) : CardValue

    /** An expression that was left as it is, because nothing asks for its value. It shows nothing. */
    @ConsistentCopyVisibility
    @Serializable
    @SerialName("unresolved")
    data class Unresolved internal constructor(internal val node: Node) : CardValue

    companion object
}

/** A component to draw: its name on the card's list and its props by name. */
@Serializable
@SerialName("element")
data class CardElement(
    val name: String,
    val props: Map<String, CardValue>,
    /** The statement it was written as. It names the component while the reply still grows around it. */
    val statement: String? = null,
    /** Read from a text that ended inside it. */
    val partial: Boolean = false,
    /** Some prop is worked out from the program's state. */
    internal val dynamic: Boolean = false,
) : CardValue {
    operator fun get(prop: String): CardValue? = props[prop]

    @Transient
    internal val levels: Int = 1 + depthOf(props.values)

    @Transient
    internal val size: Int = weightOf(props.values)
}

/** What an action prop holds: the steps a press runs, in order. */
@Serializable
@SerialName("plan")
data class CardPlan(val steps: List<CardStep>) : CardValue

@Serializable
sealed interface CardStep {
    /** Runs a `Mutation`, or reads a `Query` again. */
    @Serializable
    @SerialName("run")
    data class Run(val statement: String, val mutation: Boolean) : CardStep

    /** Sends [message] to the agent as the reader. */
    @Serializable
    @SerialName("send")
    data class ToAssistant(val message: String, val context: CardValue? = null) : CardStep

    @Serializable
    @SerialName("open")
    data class OpenUrl(val url: String) : CardStep

    /** Changes a `$name`. The value is worked out when the step runs. */
    @ConsistentCopyVisibility
    @Serializable
    @SerialName("set")
    data class Set internal constructor(val target: String, internal val value: Node) : CardStep

    @Serializable
    @SerialName("reset")
    data class Reset(val targets: List<String>) : CardStep

    /** An action of the card's list, `CopyToClipboard` for one. */
    @Serializable
    @SerialName("custom")
    data class Custom(val name: String, val params: Map<String, CardValue>) : CardStep
}

/** The value as the text a reader sees. A list, an object and a component have none. */
fun CardValue.words(): String = when (this) {
    is CardValue.Text -> value
    is CardValue.Num -> if (value.isNaN() || value.isInfinite()) "null" else jsNumberText(value)
    is CardValue.Bool -> value.toString()
    else -> ""
}

internal val CardValue.depth: Int
    get() = when (this) {
        is CardValue.Items -> levels
        is CardValue.Fields -> levels
        is CardElement -> levels
        else -> 0
    }

/** About how many things the value is made of, counting a shared one each time it is used. */
internal val CardValue.weight: Int
    get() = when (this) {
        is CardValue.Items -> size
        is CardValue.Fields -> size
        is CardElement -> size
        is CardValue.Text -> 1 + value.length / 16
        else -> 1
    }

private fun depthOf(values: Iterable<CardValue>): Int {
    var most = 0
    for (value in values) most = maxOf(most, value.depth)
    return most
}

private fun weightOf(values: Iterable<CardValue>): Int {
    var sum = 1L
    for (value in values) sum += value.weight
    return sum.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
}

internal fun Double.isWhole(): Boolean = truncate(this) == this && abs(this) < 9_007_199_254_740_992.0

/** As text, since JSON has no word for a number that is not finite. */
internal object NumberSerializer : KSerializer<Double> {
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor("CardNumber", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: Double) = encoder.encodeString(value.toString())

    override fun deserialize(decoder: Decoder): Double = decoder.decodeString().toDouble()
}
