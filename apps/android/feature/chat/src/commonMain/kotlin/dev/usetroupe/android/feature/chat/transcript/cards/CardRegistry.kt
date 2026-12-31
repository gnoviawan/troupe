package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardList

/*
 * What draws each component, by its name on the card's list. A group of components is one map in a
 * file of its own: to draw one more, add it to its group, or add a group here. A name with no entry
 * draws its children, or says that it cannot be drawn.
 */

/** One group: `drawings { draw("Badge") { element -> ... } }`. */
internal fun drawings(group: CardDrawings.() -> Unit): Map<String, CardDrawing> = CardDrawings().apply(group).entries

internal class CardDrawings {
    val entries = LinkedHashMap<String, CardDrawing>()

    /** [names] draw alike. */
    fun draw(vararg names: String, drawing: CardDrawing) = names.forEach { entries[it] = drawing }
}

private val ToolDrawings: Map<String, CardDrawing> =
    ToolLayout + ToolText + ToolLists + ToolMedia + ToolButtons + ToolFields + ToolChoices + ToolFigures + ToolFormulas + ToolPage

private val ReportDrawings: Map<String, CardDrawing> = ReportParts

internal fun cardDrawings(list: CardList): Map<String, CardDrawing> = when (list) {
    CardList.Tool -> ToolDrawings
    CardList.Report -> ReportDrawings
}
