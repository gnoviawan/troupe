package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardList
import dev.usetroupe.android.core.cards.CardSlot
import dev.usetroupe.android.core.cards.CardValue
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class ReportPartsTest {
    private fun words(text: String) = CardValue.Text(text)

    /** The names a program may use, from the lists that the engine reads. */
    private fun names(list: String): Set<String> =
        Json.parseToJsonElement(File("../../core/cards/lists/$list.json").readText()).jsonObject.getValue("components").jsonObject.keys

    /** Drawn by the component that holds them, never alone. */
    private val held = mapOf(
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

    /** Still to come: formulas and an agent's own page. */
    private val later = setOf("Math", "HtmlView")

    @Test
    fun `every component of a tool draws`() {
        assertEquals(emptySet<String>(), names("tool") - cardDrawings(CardList.Tool).keys - later)
    }

    @Test
    fun `every component of the standard list draws`() {
        val drawn = cardDrawings(CardList.Report).keys
        assertEquals(emptySet<String>(), names("library") - drawn - held.keys)
        assertTrue("what holds them draws", drawn.containsAll(held.values))
        assertEquals("a part that draws alone too is not only held", emptySet<String>(), held.keys intersect drawn)
    }

    @Test
    fun `a number in brackets links the source it counts to`() {
        val sources = listOf(Source("One", "https://one.test/a"), Source("Two", ""))
        assertEquals("Fast [\\[1\\]](<https://one.test/a>).", cited("Fast [1].", sources))
        for (same in listOf("No address [2]", "No source [3]", "No number [x] [", "A link [1](https://b.test)", "[0]", "[99999999999]")) {
            assertEquals(same, cited(same, sources))
        }
    }

    @Test
    fun `one end of a range pushes the other along`() {
        assertEquals(listOf(6.0, 6.0), movedEnd(listOf(2.0, 4.0), end = 0, at = 6.0))
        assertEquals(listOf(1.0, 1.0), movedEnd(listOf(2.0, 4.0), end = 1, at = 1.0))
        assertEquals(listOf(3.0, 4.0), movedEnd(listOf(2.0, 4.0), end = 0, at = 3.0))
        assertEquals(listOf(5.0), movedEnd(listOf(2.0), end = 0, at = 5.0))
    }

    @Test
    fun `a second press takes a pick back`() {
        assertEquals(CardValue.Items(listOf(words("a"), words("b"))), toggled(listOf("a"), "b", many = true))
        assertEquals(CardValue.Items(listOf(words("a"))), toggled(listOf("a", "b"), "b", many = true))
        assertEquals(words("b"), toggled(listOf("a"), "b", many = false))
        assertEquals(CardValue.Null, toggled(listOf("a"), "a", many = false))
    }

    @Test
    fun `a cell of words is words and one that holds a tag is drawn`() {
        val tag = CardElement("Tag", mapOf("text" to words("New")))
        assertEquals(words("Hi"), cellOf(CardElement("TextContent", mapOf("text" to words("Hi")))))
        assertEquals(words("a, b"), cellOf(CardValue.Items(listOf(words("a"), words("b")))))
        assertEquals(listOf(words("a"), tag), (cellOf(CardValue.Items(listOf(words("a"), tag))) as CardElement).children)
    }

    @Test
    fun `an edited cell says what it was`() {
        fun fields(vararg of: Pair<String, CardValue>) = CardValue.Fields(mapOf(*of))
        val columns = listOf(fields("type" to words("text"), "header" to words("Name")), fields("type" to words("number"), "key" to words("left")))
        val rows = listOf(fields("id" to words("r1"), "values" to CardValue.Items(listOf(words("Nails"), words("5")))))
        val (name, left) = editedCells("t", columns, rows) { if (it == CardSlot.Own("t#r1.1")) CardValue.Num(50.0) else null }.single()
        assertEquals(false to true, name.changed to left.changed)
        assertEquals("r1, left" to "50 (was 5)", left.entry.label to left.entry.value)
    }

    @Test
    fun `a pressed card tells which one it was`() {
        val item = CardElement(
            "SnippetCardItem",
            mapOf(
                "id" to words("x"),
                "lhs" to CardElement("IconText", mapOf("title" to words("Sunny"))),
                "rhs" to CardElement("Text", mapOf("value" to words("31"))),
            ),
        )
        val told = mapOf("itemIndex" to CardValue.Num(0.0), "itemId" to words("x"), "itemTitle" to words("Sunny"), "itemValue" to words("31"))
        assertEquals(told, aboutTile(item, 0))
    }
}
