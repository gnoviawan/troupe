package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardPage
import dev.usetroupe.android.core.cards.CardReply
import dev.usetroupe.android.core.cards.CardView
import dev.usetroupe.android.core.cards.all
import dev.usetroupe.android.core.cards.hostileLimit
import dev.usetroupe.android.core.cards.json
import dev.usetroupe.android.core.cards.onSmallStack
import dev.usetroupe.android.core.cards.readFixture
import dev.usetroupe.android.core.cards.shown
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlin.time.measureTimedValue

/**
 * A reply can hold any text. Each shape here, as long as a card may be, opens on the small stack of
 * a phone's thread, in time, and says what it left out.
 */
class HostileProgramTest {
    private val most = CardPage.MAX_PROGRAM

    private fun open(text: String): CardPage {
        assertTrue(text.length <= most, "${text.length} characters")
        lateinit var page: CardPage
        onSmallStack {
            val (opened, took) = measureTimedValue { CardPage.open(text, "card") }
            assertTrue(took < hostileLimit, "took $took")
            page = opened
        }
        return page
    }

    private fun codes(text: String) = open(text).problems.map { it.code }

    private fun assertCut(code: String, text: String) = codes(text).let { assertTrue(code in it, "$it for ${text.take(80)}") }

    private fun filled(head: String, unit: String, tail: String): String {
        val count = (most - head.length - 1) / (unit.length + tail.length)
        return head + unit.repeat(count) + "x" + tail.repeat(count)
    }

    @Test
    fun deep_brackets_are_cut_off() {
        for ((open, close) in listOf("[" to "]", "(" to ")", "{a:" to "}", "Col([" to "])", "@Abs(" to ")", "\$x ? 1 : (" to ")")) {
            assertCut("too-deep", filled("root = Col(", open, close))
        }
    }

    @Test
    fun long_chains_of_operators_are_cut_off() {
        for (text in listOf("1" + "+1".repeat(9_000), "!".repeat(9_000) + "1", "-".repeat(9_000) + "1", "x" + ".b".repeat(9_000), "x" + "[0]".repeat(9_000))) {
            assertCut("too-deep", "root = Col([Text(\"\" + $text)])\nx = {}")
        }
    }

    @Test
    fun a_long_chain_of_names_is_cut_off() {
        val chain = (0 until 2_000).joinToString("\n") { "s$it = Col([s${it + 1}])" }
        assertCut("too-deep", "root = Col([s0])\n$chain\ns2000 = Text(\"end\")")
        assertCut("too-deep", "root = Col([Text(\"\" + s0)])\n" + (0 until 2_000).joinToString("\n") { "s$it = s${it + 1} + 1" })
    }

    /** Each level needs stack in the parser, the evaluator and where a card is stored, and most on iOS. */
    @Test
    fun whatever_nests_fits_the_stack_of_a_phones_thread() {
        val links = listOf<Pair<String, String>>(
            "" to "", "[" to "]", "{a: " to "}", "Col([" to "])", "Col(@Each([1], \"a\", " to "))", "@Each([1], \"a\", " to ")", "@Abs(" to ")",
            "@Append([], " to ")", "@Sum([" to "])", "1 + " to "", "!" to "", "\$x ? 1 : " to "", "@ToAssistant(\"a\", {a: Action([" to "])})",
        )
        var programs = 0
        for ((open, close) in links) {
            val names = (0 until 200).joinToString("\n") { "s$it = ${open}s${it + 1}$close" } + "\ns200 = 1"
            val inline = open.repeat(62) + "1" + close.repeat(62)
            for ((value, rest) in listOf("s0" to names, inline to "")) for (program in listOf(
                "root = Col([$value, Text(\"\" + $value)])",
                "\$v = $value\nroot = Col([\$v, Text(\"\" + \$v)])",
                "q = Query(\"t\", {a: $value}, $value)\nroot = Col([q, Text(\"\" + q)])",
                "m = Mutation(\"t\", {})\nroot = Col([Button(\"Go\", Action([@Set(\$w, $value), @Run(m), @Set(\$v, $value), @ToAssistant(\"a\", $value)]))])",
            )) {
                onSmallStack { useAll("$program\n$rest") }
                programs++
            }
        }
        assertEquals(13 * 2 * 4, programs)
    }

    /** Opens it, answers its reads, presses its button, and stores the card and reads it back at each turn. */
    private fun useAll(program: String) {
        fun stored(view: CardView): CardView {
            val back = Json.decodeFromString(CardView.serializer(), Json.encodeToString(CardView.serializer(), view))
            assertTrue(back == view, program.take(80))
            return back
        }
        var view = CardView()
        val page = CardPage.open(program, "card", view)
        for (call in page.needed) view = stored(view.answer(call, CardReply.Done(deep)).view)
        val button = page.all("Button").firstOrNull()
        if (button != null) view = stored(view.press(page.run(button, "Go", plainSends = true) ?: return).view)
        CardPage.open(program, "card", view)
    }

    private val deep = (0 until 100).fold(json("1")) { inner, _ -> JsonArray(listOf(inner)) }

    @Test
    fun a_page_as_deep_as_a_person_can_follow_is_whole() {
        val page = open("root = Col([s0])\n" + (0 until 30).joinToString("\n") { "s$it = Col([s${it + 1}])" } + "\ns30 = Text(\"end\")")
        assertEquals(listOf("end") to emptyList(), page.shown() to page.problems)
    }

    @Test
    fun names_that_double_are_cut_off() {
        val doubling = (0 until 25).joinToString("\n") { "s$it = Col([s${it + 1}, s${it + 1}])" }
        assertCut("too-large", "root = Col([s0])\n$doubling\ns25 = Text(\"leaf\")")
        val numbers = (0 until 25).joinToString("\n") { "s$it = @Abs(s${it + 1}) + @Abs(s${it + 1})" }
        assertCut("too-large", "root = Col([Text(\"\" + s0)])\n$numbers\ns25 = 1")
    }

    @Test
    fun loops_in_loops_are_cut_off() {
        val items = (0 until 1000).joinToString(", ")
        assertCut("too-large", "root = Col(@Each(xs, \"a\", Col(@Each(xs, \"b\", Col(@Each(xs, \"c\", Text(\"x\")))))))\nxs = [$items]")
        assertCut("too-large", "x = @Range(0, 10000)\ny = @Each(x, \"a\", @Each(x, \"b\", a * b))\nroot = Text(\"\" + @Count(y))")
    }

    @Test
    fun values_that_double_are_cut_off() {
        fun doubling(each: (String) -> String) =
            "\$a0 = \"xxxxxxxxxxxxxxxx\"\n" + (1..60).joinToString("\n") { "\$a$it = ${each("\$a${it - 1}")}" } + "\nroot = Text(\"\" + \$a60)"
        assertCut("too-large", doubling { "$it + $it" })
        assertCut("too-large", doubling { "[$it, $it]" })
        assertCut("too-large", doubling { "{a: $it, b: $it}" })
        assertCut("too-large", "\$t = \"" + "a".repeat(30_000) + "\"\nroot = Text(@Replace(\$t, \"a\", \$t))")
        assertCut("too-large", "l = @Range(0, 10000)\nroot = Text(\"\" + @Count(@Each(l, \"n\", @Join(l, \"${"-".repeat(100)}\"))))")
    }

    @Test
    fun a_nested_call_costs_no_more_than_its_length() {
        val nested = "@Abs(".repeat(50) + "-3" + ")".repeat(50)
        val page = open("\$n = $nested\nroot = Col([Text(\"n \" + \$n), Text(\"m \" + $nested), Button(\"Set\", @Set(\$n, $nested))])")
        assertTrue(page.shown().containsAll(listOf("n 3", "m 3")), "${page.shown()}")
    }

    @Test
    fun a_value_that_holds_itself_ends() {
        assertCut("too-deep", "\$x = Col([\$x])\nroot = Col([Text(\"Kept\"), \$x])")
        assertCut("too-deep", "q = Query(\"t\", {}, [q])\nroot = Col([Text(\"\" + @Count(q))])")
        codes("q = Query(\"t\", {}, [q, q, q])\nroot = Col([Text(\"\" + @Count(q))])")
        codes("a = b\nb = a\nroot = Col([a])")
    }

    @Test
    fun long_searches_are_cut_off() {
        fun codes(text: String) = open(text).let { assertTrue(it.problems.isNotEmpty() || it.shown().single().toInt() > 1, "${it.shown()} for $text") }
        val rows = "r = @Range(0, 10000)\n"
        codes("${rows}root = Text(\"\" + @Count(@Each(r, \"n\", @Includes(r, 0 - n))))")
        codes("${rows}root = Text(\"\" + @Count(@Each(r, \"n\", @Sort(r, \"\", \"desc\"))))")
        codes("${rows}root = Text(\"\" + @Count(@MovingAvg(@Each(r, \"n\", {n: n}), \"n\", 5000)))")
        for (made in listOf("@Range(0, 10000)", "@Append(r, n)", "@Shuffle(r)", "@Reverse(r)")) {
            assertCut("too-large", "${rows}root = Text(\"\" + @Count(@Each(r, \"n\", $made)))")
        }
        codes("${rows}root = Text(\"\" + @Count(@Unique(@Each(r, \"n\", {n: n}))))")
        codes("root = Text(\"\" + @Count(@Bucket([{d: \"0100-01-01\"}, {d: \"9999-01-01\"}], \"d\", \"day\", \"v\", \"avg\")))")
    }

    @Test
    fun many_problems_and_many_names_end() {
        codes("root = Col([" + "Nope(1),".repeat(7_000) + "])")
        codes((0 until 5_000).joinToString("\n") { "a$it = 1" })
        codes((0 until 1_500).joinToString("\n") { "q$it = Query(\"t\", {a: q${(it * 7) % 1_500}, b: q${(it * 3 + 1) % 1_500}})" } + "\nroot = Col([])")
        codes((0 until 1_500).joinToString("\n") { "q$it = Query(\"t\", {a: $it})" } + "\nroot = Col([])")
    }

    @Test
    fun a_program_that_is_too_long_draws_nothing() {
        val page = CardPage.open("root = Text(\"${"x".repeat(most)}\")", "card")
        assertNull(page.root)
        val wide = CardPage.open("root = Text(\"${"é".repeat(most / 2)}\")", "card")
        assertNull(wide.root, "the limit is in bytes")
    }

    @Test
    fun any_text_gives_a_page() {
        for (text in listOf("", "\n", "=", "root =", "root = ", "\$ = 1", "root = Col(", "\"", "```", "```openui", "\uD800", "root = Text(\"\\uD800\")", "@", "root = @", "root = ?:", "//", "a".repeat(9_000))) open(text)
    }

    /** What a card shows while its reply arrives, at each length it has on the way. */
    @Test
    fun every_beginning_of_a_program_opens() {
        val program = readFixture("samples/drivetrain.oui")
        var drew = 0
        onSmallStack {
            for (end in 0..program.length step 7) if (CardPage.open(program.substring(0, end), "card", whole = false).root != null) drew++
        }
        assertTrue(drew > 500, "$drew of them draw")
        val page = CardPage.open(program, "card", CardView())
        assertNotNull(page.root)
        assertTrue(!page.broken, "${page.problems}")
        assertTrue("Gear ratio" in page.shown() && "2 : 1" in page.shown(), "${page.shown()}")
    }
}
