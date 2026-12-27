package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.forms.isWeb
import dev.usetroupe.android.core.cards.lang.jsTrim
import dev.usetroupe.android.core.cards.lang.jsonText

/** The library's action that puts text on the clipboard. */
private const val COPY = "CopyToClipboard"

/** Whether a press sends the reader's words to the agent. One without a plan does. */
internal fun CardPlan?.sends(): Boolean = this == null || steps.any { it is CardStep.ToAssistant }

/** Whether a card can do every step. */
internal fun CardPlan.canRun(): Boolean = steps.isNotEmpty() && steps.all { it !is CardStep.Custom || it.name == COPY }

/**
 * An action written as an object, as older programs do: `{type: "open_url", url}`, or a message with
 * its `context`. Null for any other, which is a host's own.
 */
internal fun planOf(action: CardValue.Fields, label: String): CardPlan? {
    fun param(name: String): CardValue? =
        (action[name] ?: (action["params"] as? CardValue.Fields)?.get(name))?.takeUnless { it == CardValue.Null }
    val step = when (action["type"]?.words().orEmpty()) {
        "open_url" -> CardStep.OpenUrl((param("url") ?: return null).words())
        "", "continue_conversation" -> CardStep.ToAssistant(label, param("context"))
        else -> return null
    }
    return CardPlan(listOf(step))
}

/** The plan with the item it was pressed on beside what it sends. */
internal fun CardPlan.with(item: Map<String, CardValue>): CardPlan {
    val chosen = "Selected item: ${CardValue.Fields(item).jsonText()}"
    return CardPlan(
        steps.map { step ->
            if (step !is CardStep.ToAssistant) return@map step
            val before = step.context?.let { if (it is CardValue.Text) it.value else it.jsonText() }
            step.copy(context = CardValue.Text(if (before == null) chosen else "$before\n$chosen"))
        },
    )
}

/** What the step asks of the app. Null for one that no card does, or that has nothing to do it with. */
internal fun CardStep.ask(entries: List<CardEntry>): CardAsk? = when (this) {
    is CardStep.ToAssistant -> CardAsk.Send(
        buildString {
            append(message)
            for (entry in entries) append("\n- ").append(entry.label).append(": ").append(entry.value)
            if (context != null) append("\n\n").append(context.words().ifEmpty { context.jsonText() })
        },
    )
    is CardStep.OpenUrl -> if (isWeb(url)) CardAsk.OpenUrl(jsTrim(url)) else null
    is CardStep.Custom -> params["text"]?.words()?.takeIf { name == COPY && it.isNotEmpty() }?.let { CardAsk.Copy(it) }
    else -> null
}

/** What [value] says in the message that a form sends. */
internal fun said(value: CardValue): String = when (value) {
    is CardValue.Bool -> if (value.value) "yes" else "no"
    is CardValue.Items -> value.items.joinToString(", ") { said(it) }
    is CardValue.Fields -> if ("from" in value.fields || "to" in value.fields) {
        val ends = listOf("from", "to").map { value[it]?.words().orEmpty().ifEmpty { "open" } }
        "${ends[0]} to ${ends[1]}"
    } else {
        // Boxes by name: the ticked ones.
        value.fields.filterValues { it == CardValue.Bool(true) }.keys.joinToString(", ")
    }
    else -> value.words()
}

/** A prop's words, or nothing without it. */
internal fun CardElement.words(prop: String): String = this[prop]?.words().orEmpty()
