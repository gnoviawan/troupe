package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.CardPage
import dev.usetroupe.android.core.cards.CardText
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.CardWorld
import dev.usetroupe.android.core.cards.at
import dev.usetroupe.android.core.cards.close
import dev.usetroupe.android.core.cards.items
import dev.usetroupe.android.core.cards.json
import dev.usetroupe.android.core.cards.lang.Collated
import dev.usetroupe.android.core.cards.lang.TOOL_JSON
import dev.usetroupe.android.core.cards.lang.toJson
import dev.usetroupe.android.core.cards.onSmallStack
import dev.usetroupe.android.core.cards.readFixture
import dev.usetroupe.android.core.cards.shown
import dev.usetroupe.android.core.cards.string
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.double
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * The functions against results recorded from the published library they follow
 * (`fixtures/functions/cases.json`): statements, an expression, its value, and the clock's zone or
 * the random numbers it had.
 */
class RecordedFunctionsTest {
    /** The recording's clock, 2026-10-09T21:30Z, its random numbers, and a zone some minutes on. */
    private class Recorded(minutes: Double = 0.0, private val draws: List<Double> = emptyList()) : CardWorld {
        private val offset = minutes * 60_000.0
        private var drawn = 0
        override val now = 1_791_581_400_000.0

        override fun offset(at: Double) = offset

        override fun random() = if (draws.isEmpty()) 0.5 else draws[drawn++ % draws.size]
    }

    /** What [expression] gives inside a program, parsed and checked as an agent's is. */
    private fun value(statements: String, expression: String, world: CardWorld): JsonElement {
        val page = CardPage.open("${statements}root = Table([\"v\"], [[$expression]])", "card", whole = false, world = world)
        val row = (page.root?.get("rows") as? CardValue.Items)?.items?.firstOrNull() as? CardValue.Items
        return row?.items?.firstOrNull()?.toJson() ?: JsonNull
    }

    @Test
    fun every_function_gives_its_recorded_results() {
        val cases = json(readFixture("functions/cases.json")).items()
        val wrong = cases.mapNotNull { case ->
            val (statements, expression, expected) = case.items()
            val world = case.items().getOrNull(3)
            val recorded = Recorded(
                minutes = (world.at("offset") as? JsonPrimitive)?.double ?: 0.0,
                draws = world.at("draws").items().map { (it as JsonPrimitive).double },
            )
            val got = value(statements.string()!!, expression.string()!!, recorded)
            if (close(got, expected)) null else "${statements.string()!!.replace("\n", "; ")} ${expression.string()}: $got, not $expected"
        }
        assertEquals(1342, cases.size, "results compared")
        assertTrue(wrong.isEmpty(), "${wrong.size} of ${cases.size} differ:\n${wrong.joinToString("\n")}")
    }

    private val names = json(TOOL_JSON).at("schema").at("functions") as JsonObject

    @Test
    fun every_function_has_recorded_results() {
        val recorded = json(readFixture("functions/cases.json")).items().map { "${it.items()[0]} ${it.items()[1]}" }
        assertEquals(59, names.size)
        assertEquals(emptyList(), names.keys.filter { name -> recorded.none { "@$name(" in it } })
    }

    /** An agent may hand any function anything. The worst it gives is nothing. */
    @Test
    fun no_argument_makes_a_function_fail_the_card() {
        val odd = listOf("null", "true", "-1", "1e308", "0 / 0", "\"\"", "\"9999-99-99\"", "\"-271821-04-20\"", "\"\uD800\"", "[]", "[null, {}, [1]]", "{}", "r", "Text(\"t\")")
        var calls = 0
        onSmallStack {
            for ((name, definition) in names) {
                val most = (definition.at("params").at("properties") as JsonObject).size
                for (first in odd) for (rest in odd) {
                    val args = List(most) { if (it == 0) first else rest }.joinToString(", ")
                    val page = CardPage.open("root = Col([Text(\"Kept\"), Text(\"\" + @$name($args))])\nr = @Range(0, 10000)", "card", world = Recorded())
                    assertTrue(page.shown().firstOrNull() == "Kept", "@$name($args) gives ${page.shown()} ${page.problems}")
                    calls++
                }
            }
        }
        assertEquals(59 * 14 * 14, calls)
    }

    @Test
    fun amounts_read_as_their_currency_writes_them() {
        fun shown(args: String) = value("", "@Format($args)", Recorded()).string()
        assertEquals("$1,234.50", shown("1234.5, \"currency\""))
        assertEquals("¥1,235", shown("1234.5, \"currency\", 0, \"yen\""))
        assertEquals("¥1,235", shown("1234.5, \"currency\", null, \"JPY\""))
        assertEquals("IDR\u00A01,500,000", shown("1500000, \"currency\", 0, \"IDR\""))
        assertEquals("0", shown("-0.001"), "no minus on zero")
    }

    @Test
    fun a_card_writes_its_own_numbers_the_same_way() {
        assertEquals("1.2M", CardText.format(1_234_567.0, "compact"))
        assertEquals("$12.00", CardText.format(12.0, "currency"))
        assertEquals("33.3%", CardText.format(33.333, "percent"))
        assertEquals(null, CardText.format(Double.NaN))
        assertEquals(0.3, CardText.clean(0.1 * 3))
        assertEquals("2026-10-09", CardText.today(Recorded()))
        assertEquals("2026-10-10", CardText.today(Recorded(minutes = 180.0)), "the reader's day")
    }

    /** A clock an hour ahead until 01:00Z on 2026-10-25 and then on UTC, as London's is. */
    @Test
    fun a_time_without_a_zone_is_read_on_the_readers_clock() {
        val london = object : CardWorld {
            override val now = 0.0

            override fun offset(at: Double) = if (at < 1_792_890_000_000.0) 3_600_000.0 else 0.0

            override fun random() = 0.0
        }
        fun shown(date: String) = value("", "@FormatDate(\"$date\", \"datetime\")", london).string()
        assertEquals("Oct 24, 10:30 PM", shown("2026-10-24T21:30Z"))
        assertEquals("Oct 25, 9:30 PM", shown("2026-10-25T21:30Z"))
        assertEquals("Oct 24, 9:30 PM", shown("2026-10-24T21:30"))
        assertEquals("Oct 25, 12:30 AM", shown("2026-10-25T00:30"))
        assertEquals("Oct 25, 1:30 AM", shown("2026-10-25T01:30"))
        assertEquals("Oct 25, 9:05 AM", shown("2026-10-25T09:05"))
    }

    @Test
    fun sorted_text_ignores_case_and_accents() {
        val names = listOf("b", "Éa", "C", "eb", "a", "10x", "A", "-").sortedBy { Collated(it) }
        assertEquals(listOf("-", "10x", "a", "A", "b", "C", "Éa", "eb"), names)
    }
}
