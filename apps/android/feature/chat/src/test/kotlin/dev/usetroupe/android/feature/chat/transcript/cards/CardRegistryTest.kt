package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardList
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Test

/** The lists agents are taught (`:core:cards`' `lists`) against what this app draws. */
class CardRegistryTest {
    /** Formulas and the pages an agent writes, which come with R11. */
    private val toCome = setOf("Math", "HtmlView")

    /** Parts of the standard list that only the component beside them draws. */
    private val parts = mapOf(
        "Col" to "Table",
        "Series" to "BarChart",
        "Slice" to "PieChart",
        "ScatterSeries" to "ScatterChart",
        "Point" to "ScatterChart",
        "SelectItem" to "Select",
        "CheckBoxItem" to "CheckBoxGroup",
        "RadioItem" to "RadioGroup",
        "SwitchItem" to "SwitchGroup",
        "ChipItem" to "Chips",
        "OptionCard" to "OptionCards",
        "TabItem" to "Tabs",
        "AccordionItem" to "Accordion",
        "StepsItem" to "Steps",
        "ListItem" to "ListBlock",
        "SectionItem" to "SectionBlock",
    )

    private fun taught(list: String): Set<String> =
        Json.parseToJsonElement(File("../../core/cards/lists/$list.json").readText()).jsonObject.getValue("components").jsonObject.keys

    @Test
    fun `every component of the tool list is drawn or on the list of what is still to come`() {
        val drawn = cardDrawings(CardList.Tool).keys
        assertEquals("not drawn", emptySet<String>(), taught("tool") - drawn - toCome)
        assertEquals("not taught", emptySet<String>(), drawn - taught("tool"))
        assertEquals("drawn by now, so no longer to come", emptySet<String>(), drawn intersect toCome)
    }

    @Test
    fun `every component of the standard list is drawn or part of one that is`() {
        val drawn = cardDrawings(CardList.Report).keys
        assertEquals("not drawn", emptySet<String>(), taught("library") - drawn - parts.keys)
        assertEquals("not taught", emptySet<String>(), drawn - taught("library"))
        assertEquals("what holds a part is not drawn", emptySet<String>(), parts.values.toSet() - drawn)
        assertEquals("drawn alone too, so no part", emptySet<String>(), parts.keys intersect drawn)
    }
}
