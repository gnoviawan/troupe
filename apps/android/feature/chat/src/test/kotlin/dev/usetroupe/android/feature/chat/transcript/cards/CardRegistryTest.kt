package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardList
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Test

/** The lists agents are taught (`:core:cards`' `lists`) against what this app draws. */
class CardRegistryTest {
    /** Charts, drawings and formulas, which come with R10. */
    private val figures = setOf("Chart", "Svg", "Circle", "Ellipse", "Rect", "Line", "Path", "Polyline", "Polygon", "SvgText", "G", "Math")

    /** Pages an agent writes, which come with R11. */
    private val pages = setOf("HtmlView")

    private fun taught(list: String): Set<String> =
        Json.parseToJsonElement(File("../../core/cards/lists/$list.json").readText()).jsonObject.getValue("components").jsonObject.keys

    @Test
    fun `every component of the tool list is drawn or on the list of what is still to come`() {
        val drawn = cardDrawings(CardList.Tool).keys
        assertEquals("not drawn", emptySet<String>(), taught("tool") - drawn - figures - pages)
        assertEquals("not taught", emptySet<String>(), drawn - taught("tool"))
        assertEquals("drawn by now, so no longer to come", emptySet<String>(), drawn intersect (figures + pages))
    }
}
