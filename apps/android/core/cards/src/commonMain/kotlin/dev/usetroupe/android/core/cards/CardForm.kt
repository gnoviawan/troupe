package dev.usetroupe.android.core.cards

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/** Where a control keeps its value. */
@Serializable(CardSlotSerializer::class)
sealed interface CardSlot {
    /** The program's `$name`, which other parts of the card read. */
    data class State(val name: String) : CardSlot

    /** Its own, by the control's place in the card. Only its form sends it. */
    data class Own(val place: String) : CardSlot
}

/** The `$name`, or the place. */
internal val CardSlot.name: String
    get() = when (this) {
        is CardSlot.State -> name
        is CardSlot.Own -> place
    }

/** How a text field's words stand for its value. */
enum class CardTyped {
    Text,

    /** A number, or [CardValue.Null] for anything that is not one. */
    Number,
}

/** One control as the card holds it now. */
data class CardField(
    val slot: CardSlot,
    val value: CardValue,
    val label: String,
    /** Why the value does not do, to show at the field. Null until the reader tried to send the form. */
    val problem: String?,
    /** What the field adds to its form's message. Null when it is empty. */
    val entry: CardEntry?,
    /** Whether the value breaks the field's rules, said or not. */
    val wrong: Boolean,
)

/** What one field of a form holds, by its label. */
@Serializable
data class CardEntry(val label: String, val value: String)

/** A form as its buttons send it. */
data class CardForm(
    val name: String,
    val entries: List<CardEntry>,
    val wrong: Boolean,
) {
    constructor(name: String, fields: List<CardField>) : this(name, fields.mapNotNull { it.entry }, fields.any { it.wrong })
}

/** As one string, since a slot is a key of the view's maps. */
internal object CardSlotSerializer : KSerializer<CardSlot> {
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor("CardSlot", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: CardSlot) = encoder.encodeString(
        when (value) {
            is CardSlot.State -> "s${value.name}"
            is CardSlot.Own -> "o${value.place}"
        },
    )

    override fun deserialize(decoder: Decoder): CardSlot {
        val text = decoder.decodeString()
        return if (text.startsWith("s")) CardSlot.State(text.drop(1)) else CardSlot.Own(text.drop(1))
    }
}
