package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words

/** What draws each component of the standard list. */
internal val ReportParts: Map<String, CardDrawing> =
    ReportLayout + ReportText + ReportFields + ReportTables + ReportTiles + ReportFigures

/** This component as the tool list's [name], with [props] over its own: both lists draw one control alike. */
internal fun CardElement.recast(name: String, vararg props: Pair<String, CardValue>): CardElement = copy(name = name, props = this.props + props)

/** The component in a prop. */
internal fun CardElement.inner(prop: String): CardElement? = this[prop] as? CardElement

/** The objects in a list prop. */
internal fun CardElement.fields(prop: String): List<CardValue.Fields> = items(prop).filterIsInstance<CardValue.Fields>()

internal fun CardValue.Fields.text(name: String): String = this[name]?.words().orEmpty()

/** The scope of a child, at [step] of this one. */
internal fun CardScope.at(step: Any, form: CardFormFields? = this.form): CardScope = CardScope(face, "$place.$step", form)

/** Components that lay their content out only once they are measured. */
private val Unsized = setOf("Table", "EditableTable", "MarkDownRenderer")

/** Whether [value] can be asked for its size before it is measured. */
internal fun tellsSize(value: CardValue): Boolean = when (value) {
    is CardElement -> value.name !in Unsized && value.props.values.all(::tellsSize)
    is CardValue.Items -> value.items.all(::tellsSize)
    is CardValue.Text -> '|' !in value.value || '\n' !in value.value
    else -> true
}
