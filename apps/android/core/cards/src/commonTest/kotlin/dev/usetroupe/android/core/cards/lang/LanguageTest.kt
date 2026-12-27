package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardList
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.assertJson
import dev.usetroupe.android.core.cards.json
import dev.usetroupe.android.core.cards.readFixture
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** What version 1.1 of the language added, which its published fixtures do not cover yet, and the two lists. */
class LanguageTest {
    private val library = Library.read(readFixture("openui-1.0/library.json"))

    private fun parse(text: String) = Program.parse(text, library)

    private fun codes(program: Program) = program.problems.map { it.code }

    private fun runtime(text: String) = Runtime(parse(text), { name, _, _ -> throw CardFault(name) })

    @Test
    fun the_program_is_found_among_fences() {
        for (text in listOf(
            // A block tagged as a script is not the program.
            "Here:\n```openui-js\nlet x = 1\n```\n```openui\nroot = Stack([])\n```",
            // Backticks that close on their line are inline code, and code may follow the tag.
            "Use ```x``` inline\n```openui root = Stack([])\n```",
            // A stray closing fence and a script after the program: the text outside is the program.
            "root = Stack([])\n```\n```js\nfoo()\n```",
        )) {
            val program = parse(text)
            assertNotNull(program.root, text)
            assertEquals(emptyList(), codes(program), text)
        }
    }

    @Test
    fun maths_over_lists() {
        val state = parse("\$r = @Round([1.26, [2.55, null]], 1)\n\$f = @Floor([1.9, -1.1])\n\$c = @Ceil([1.1])\n\$a = @Abs([-2, [-3]])\nroot = Stack([])").state
        assertJson("[1.3, [2.6, 0]]", state.getValue("\$r"))
        assertJson("[1, -2]", state.getValue("\$f"))
        assertJson("[2]", state.getValue("\$c"))
        assertJson("[2, [3]]", state.getValue("\$a"))
    }

    @Test
    fun a_default_is_worked_out_once_from_those_above_it() {
        val state = parse("\$a = 2\n\$total = 1 + 2\n\$tax = \$a * 0.5\n\$late = \$b\n\$b = 5\n\$list = [\$a, {x: \$a + 1}]\nroot = Stack([])").state
        assertJson("3", state.getValue("\$total"))
        assertJson("1", state.getValue("\$tax"))
        assertJson("null", state.getValue("\$late"), "declared after it")
        assertJson("[2, {\"x\": 3}]", state.getValue("\$list"))
    }

    @Test
    fun queries_that_read_each_other_never_run() {
        val loop = "q1 = Query(\"t\", {x: q2.rows}, {rows: []})\nq2 = Query(\"t\", {x: q1.rows}, {rows: []})\nroot = Stack([])"
        assertTrue("query-cycle" in codes(parse(loop)))
        assertEquals(emptyList(), runtime(loop).reads())
        assertTrue("query-cycle" in codes(parse("q1 = Query(\"t\", {x: q1.rows}, {rows: []})\nroot = Stack([])")), "one that reads itself")
        val chain = "q1 = Query(\"t\", {}, {rows: []})\nq2 = Query(\"t\", {x: q1.rows}, {rows: []})\nroot = Stack([])"
        assertEquals(emptyList(), codes(parse(chain)), "one that waits for another is fine")
    }

    @Test
    fun a_query_waits_for_the_one_it_reads() {
        val runtime = runtime("root = Stack([Metric(\"n\", @Count(details.rows))])\nfirst = Query(\"a\", {}, {id: null})\ndetails = Query(\"b\", {id: first.id}, {rows: []})")
        val first = runtime.reads()
        assertEquals(listOf("a"), first.map { it.tool })
        val then = runtime.deliver(first[0], CardValue.of(json("{\"id\": 7}")))
        assertEquals(listOf(Fetch("details", "b", json("{\"id\": 7}"))), then)
        assertEquals(emptyList(), runtime.deliver(then[0], CardValue.of(json("{\"rows\": [1, 2]}"))))
        val again = runtime.reads(setOf("first"))
        val changed = runtime.deliver(again.single(), CardValue.of(json("{\"id\": 8}")))
        assertEquals(listOf(json("{\"id\": 8}")), changed.map { it.args })
        assertEquals(emptyList(), runtime.deliver(then[0], CardValue.Null), "an answer to an old question")
    }

    @Test
    fun a_state_reached_through_a_statement_reads_again() {
        val runtime = runtime("root = Stack([])\n\$q = \"all\"\nfilter = \$q\nruns = Query(\"runs\", {filter: filter}, {rows: []})")
        assertEquals(json("{\"filter\": \"all\"}"), runtime.reads().single().args)
        runtime.write("\$q", CardValue.Text("mine"))
        assertEquals(json("{\"filter\": \"mine\"}"), runtime.reads().single().args)
        assertEquals(emptyList(), runtime.reads(), "asked for once")
    }

    @Test
    fun a_named_prop_type_is_checked_like_one_written_in_place() {
        val named = Library.read(
            """{"id": "named", "version": "1.0.0", "root": "Stack", "schema": {
              "properties": {"Stack": {"${'$'}ref": "#/${'$'}defs/Stack"}, "Badge": {"${'$'}ref": "#/${'$'}defs/Badge"}},
              "${'$'}defs": {
                "Tone": {"type": "string", "enum": ["calm", "loud"]},
                "Stack": {"type": "object", "properties": {"children": {"type": "array", "items": {}}}, "required": ["children"]},
                "Badge": {"type": "object", "properties": {"text": {"type": "string"}, "tone": {"${'$'}ref": "#/${'$'}defs/Tone"}}, "required": ["text"]}}},
              "components": {}}""",
        )
        assertEquals(emptyList(), codes(Program.parse("root = Stack([Badge(\"ok\", \"calm\")])", named)))
        assertEquals(listOf("type-mismatch"), codes(Program.parse("root = Stack([Badge(\"ok\", \"shouty\")])", named)))
    }

    @Test
    fun the_two_lists_have_what_the_cards_draw() {
        val report = Library.of(CardList.Report)
        val tool = Library.of(CardList.Tool)
        assertEquals(86 to "Stack", report.components.size to report.root)
        assertEquals(52 to "Col", tool.components.size to tool.root)
        assertNotNull(report.call("Format"), "a report may call the functions too")
        assertEquals(null, report.call("Slice"), "a component keeps its name")
    }
}
