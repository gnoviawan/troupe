package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.lang.Node
import dev.usetroupe.android.core.cards.lang.mapped
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.descriptors.listSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/**
 * Stores a tree as a flat list of its [parts], each before those inside it. JSON inside JSON needs
 * more stack for each level than anything else the engine does, and a phone's thread has little.
 */
@OptIn(ExperimentalSerializationApi::class)
internal abstract class FlatSerializer<T, P>(name: String, parts: () -> KSerializer<P>) : KSerializer<T> {
    private val parts by lazy { ListSerializer(parts()) }

    override val descriptor: SerialDescriptor = SerialDescriptor(name, listSerialDescriptor<String>())

    protected abstract fun lay(value: T, out: MutableList<P>)

    protected abstract fun raise(parts: Iterator<P>): T

    override fun serialize(encoder: Encoder, value: T) = encoder.encodeSerializableValue(parts, buildList { lay(value, this) })

    override fun deserialize(decoder: Decoder): T = raise(decoder.decodeSerializableValue(parts).iterator())
}

/** The nodes inside a node leave a null in their place. */
internal object FlatNodeSerializer : FlatSerializer<Node, Node>("CardExpression", { Node.serializer() }) {
    override fun lay(value: Node, out: MutableList<Node>) {
        val at = out.size
        out += value
        out[at] = value.mapped {
            lay(it, out)
            Node.Null
        }
    }

    override fun raise(parts: Iterator<Node>): Node = parts.next().mapped { raise(parts) }
}

/** A value without those inside it: a list says how many follow, an object and a component their names. */
@Serializable
internal sealed interface ValuePart {
    @Serializable
    @SerialName("null")
    data object Null : ValuePart

    @Serializable
    @SerialName("bool")
    class Bool(val value: Boolean) : ValuePart

    @Serializable
    @SerialName("num")
    class Num(val value: CardValue.Num) : ValuePart

    @Serializable
    @SerialName("text")
    class Text(val value: String) : ValuePart

    @Serializable
    @SerialName("list")
    class Items(val size: Int) : ValuePart

    @Serializable
    @SerialName("map")
    class Fields(val names: List<String>) : ValuePart

    @Serializable
    @SerialName("bind")
    class Bind(val name: String) : ValuePart

    @Serializable
    @SerialName("unresolved")
    class Unresolved(@Serializable(FlatNodeSerializer::class) val node: Node) : ValuePart

    @Serializable
    @SerialName("element")
    class Element(
        val name: String,
        val props: List<String>,
        val statement: String?,
        val partial: Boolean,
        val dynamic: Boolean,
    ) : ValuePart

    @Serializable
    @SerialName("plan")
    class Plan(val steps: List<CardStep>) : ValuePart
}

internal object FlatValueSerializer : FlatSerializer<CardValue, ValuePart>("CardValue", { ValuePart.serializer() }) {
    override fun lay(value: CardValue, out: MutableList<ValuePart>) {
        out += part(value)
        when (value) {
            is CardValue.Items -> for (item in value.items) lay(item, out)
            is CardValue.Fields -> for (field in value.fields.values) lay(field, out)
            is CardElement -> for (prop in value.props.values) lay(prop, out)
            else -> {}
        }
    }

    private fun part(value: CardValue): ValuePart = when (value) {
        CardValue.Null -> ValuePart.Null
        is CardValue.Bool -> ValuePart.Bool(value.value)
        is CardValue.Num -> ValuePart.Num(value)
        is CardValue.Text -> ValuePart.Text(value.value)
        is CardValue.Items -> ValuePart.Items(value.items.size)
        is CardValue.Fields -> ValuePart.Fields(value.fields.keys.toList())
        is CardValue.Bind -> ValuePart.Bind(value.name)
        is CardValue.Unresolved -> ValuePart.Unresolved(value.node)
        is CardElement -> ValuePart.Element(value.name, value.props.keys.toList(), value.statement, value.partial, value.dynamic)
        is CardPlan -> ValuePart.Plan(value.steps)
    }

    override fun raise(parts: Iterator<ValuePart>): CardValue = when (val part = parts.next()) {
        ValuePart.Null -> CardValue.Null
        is ValuePart.Bool -> CardValue.Bool(part.value)
        is ValuePart.Num -> part.value
        is ValuePart.Text -> CardValue.Text(part.value)
        is ValuePart.Items -> CardValue.Items(items(part.size, parts))
        is ValuePart.Fields -> CardValue.Fields(fields(part.names, parts))
        is ValuePart.Bind -> CardValue.Bind(part.name)
        is ValuePart.Unresolved -> CardValue.Unresolved(part.node)
        is ValuePart.Element -> CardElement(part.name, fields(part.props, parts), part.statement, part.partial, part.dynamic)
        is ValuePart.Plan -> CardPlan(part.steps)
    }

    private fun items(size: Int, parts: Iterator<ValuePart>): List<CardValue> {
        val out = ArrayList<CardValue>()
        repeat(size) { out += raise(parts) }
        return out
    }

    private fun fields(names: List<String>, parts: Iterator<ValuePart>): Map<String, CardValue> {
        val out = LinkedHashMap<String, CardValue>()
        for (name in names) out[name] = raise(parts)
        return out
    }
}

/** As text, since JSON has no word for a number that is not finite. */
internal object NumberSerializer : KSerializer<CardValue.Num> {
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor("CardNumber", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: CardValue.Num) = encoder.encodeString(value.value.toString())

    override fun deserialize(decoder: Decoder): CardValue.Num = CardValue.Num(decoder.decodeString().toDouble())
}
