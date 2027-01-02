package dev.usetroupe.android.core.cards

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** One call of a project's tool, for the statement of the program that names it. */
@Serializable
data class CardCall(
    val card: String,
    val program: String,
    val statement: String,
    val tool: String,
    val args: JsonElement,
    /** Whether a press asked for it, rather than the card's own reading. */
    val mutation: Boolean,
) {
    /** The tool as a person says it: `mcp__github__list_issues` is "list_issues on github". */
    val spoken: String
        get() {
            val named = tool.removePrefix("mcp__").takeIf { it != tool && "__" in it }?.split("__", limit = 2)
                ?: tool.split(".", limit = 2).takeIf { it.size == 2 }
            return named?.let { (server, name) -> "$name on $server" } ?: tool
        }

    /** The arguments for a person to check before they allow the call, a line for each. */
    fun argsToRead(): ArgsToRead {
        fun one(value: JsonElement): String = if (value is JsonPrimitive && value.isString) value.content else value.toString()
        val lines = when (val args = args) {
            is JsonObject -> args.entries.joinToString("\n") { (name, value) -> "$name: ${one(value)}" }
            else -> one(args)
        }
        if (lines.length <= LONGEST) return ArgsToRead(lines, whole = true)
        val cut = if (lines[LONGEST - 1].isHighSurrogate()) LONGEST - 1 else LONGEST
        return ArgsToRead("${lines.take(cut)}…\n(${lines.length} characters in all)", whole = false)
    }

    /** Nobody can allow what they cannot read in full, so offer that only when it is [whole]. */
    data class ArgsToRead(val text: String, val whole: Boolean)

    /** Whether both ask the same of the same tool. */
    internal fun same(other: CardCall): Boolean =
        statement == other.statement && tool == other.tool && args == other.args
}

/** The longest arguments a person is asked to check, in characters. */
private const val LONGEST = 4_000

/** How a call ended. */
sealed interface CardReply {
    data class Done(val value: JsonElement) : CardReply

    /** The tool can change things, so it did not run and waits for the reader's word. */
    data object Asks : CardReply

    data class Failed(val why: String) : CardReply
}

/** A call the card cannot go on with by itself. */
@Serializable
sealed interface CardHeld {
    val call: CardCall

    /** It waits for the reader. [CardView.decide] takes their word. */
    @Serializable
    data class Asks(override val call: CardCall) : CardHeld

    /** The reader turned it down. */
    @Serializable
    data class Declined(override val call: CardCall) : CardHeld

    /** It did not finish. A read can be asked again with [CardEdit.Retry]. */
    @Serializable
    data class Failed(override val call: CardCall, val why: String) : CardHeld
}
