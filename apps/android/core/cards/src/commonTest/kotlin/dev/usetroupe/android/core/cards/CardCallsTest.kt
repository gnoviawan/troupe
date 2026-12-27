package dev.usetroupe.android.core.cards

import kotlinx.serialization.json.JsonElement
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** What a card's queries and mutations ask of the app, and that nothing runs before the reader allowed it. */
class CardCallsTest {
    private val reads = """
        ${'$'}team = "red"
        issues = Query("mcp__github__list_issues", {team: ${'$'}team}, {rows: []}, 30)
        root = Card([TextContent("Open: " + @Count(issues.rows)), Button("Blue", Action([@Set(${'$'}team, "blue")])), Button("Again", Action([@Run(issues)]))])
    """.trimIndent()

    private val writes = """
        close = Mutation("github.close_issue", {number: 7})
        root = Card([Button("Close it", Action([@Run(close), @ToAssistant("Closed.")])), TextContent("Status " + close.status)])
    """.trimIndent()

    /** A chat with one card in it. */
    private class Chat(val program: String) {
        var view = CardView()
        val asks = ArrayList<CardAsk>()

        val page: CardPage get() = CardPage.open(program, "card", view)

        val calls: List<CardAsk.Call> get() = asks.filterIsInstance<CardAsk.Call>()

        fun take(outcome: CardOutcome) {
            view = outcome.view
            asks += outcome.asks
        }

        fun press(label: String) {
            val page = page
            take(view.press(page.run(page.one("Button", label), label, plainSends = true)!!))
        }

        fun answer(call: CardCall, reply: CardReply) = take(view.answer(call, reply))

        fun says(words: String) = words in page.shown()

        fun tick(now: Double): CardTick = view.tick(now).also { view = it.view }
    }

    private fun rows(count: Int): CardReply = CardReply.Done(json("{\"rows\": ${List(count) { 1 }}}"))

    @Test
    fun a_query_asks_once_its_reply_is_written_and_shows_the_answer() {
        val chat = Chat(reads)
        assertEquals(emptyList(), CardPage.open(reads, "card", whole = false).needed, "while the reply arrives")
        val call = chat.page.needed.single()
        assertEquals<Pair<String, JsonElement>>("mcp__github__list_issues" to json("{\"team\": \"red\"}"), call.tool to call.args)
        assertEquals("list_issues on github", call.spoken)
        assertTrue(chat.says("Open: 0"))
        chat.answer(call, rows(3))
        assertTrue(chat.says("Open: 3"))
        assertEquals(emptyList(), chat.page.needed, "an answer is not asked for again")
    }

    @Test
    fun other_arguments_and_a_run_read_again() {
        val chat = Chat(reads)
        chat.answer(chat.page.needed.single(), rows(1))
        chat.press("Blue")
        val blue = chat.page.needed.single()
        assertEquals(json("{\"team\": \"blue\"}"), blue.args)
        assertTrue(chat.says("Open: 1"), "the old answer stays until the new one is there")
        chat.answer(blue, rows(2))
        chat.press("Again")
        assertEquals(listOf(blue), chat.page.needed)
        assertTrue(chat.says("Open: 2"))
    }

    @Test
    fun a_query_with_a_refresh_reads_again_after_that_long() {
        val chat = Chat(reads)
        val call = chat.page.needed.single()
        chat.answer(call, rows(1))
        assertEquals(130.0, chat.tick(100.0).next)
        assertEquals(false, chat.tick(129.0).changed)
        assertEquals(emptyList(), chat.page.needed)
        assertEquals(true, chat.tick(130.0).changed)
        assertEquals(listOf(call), chat.page.needed)
    }

    @Test
    fun a_failed_read_says_why_and_is_asked_again_only_on_a_press() {
        val chat = Chat(reads)
        val call = chat.page.needed.single()
        chat.answer(call, rows(1))
        chat.press("Again")
        chat.answer(call, CardReply.Failed("No network."))
        assertEquals(listOf<CardHeld>(CardHeld.Failed(call, "No network.")), chat.view.held)
        assertEquals(emptyList(), chat.page.needed)
        chat.view = chat.view.apply(CardEdit.Retry(call.statement))
        assertEquals(listOf(call), chat.page.needed)
        assertEquals(emptyList(), chat.view.held)
    }

    @Test
    fun a_read_that_may_change_things_waits_for_the_reader_and_never_repeats_by_itself() {
        val chat = Chat(reads)
        val call = chat.page.needed.single()
        chat.answer(call, CardReply.Asks)
        assertEquals(listOf<CardHeld>(CardHeld.Asks(call)), chat.view.held)
        assertEquals(CardCall.ArgsToRead("team: red", whole = true), call.argsToRead())
        assertEquals(emptyList(), chat.page.needed)
        chat.take(chat.view.decide(call, allow = true))
        assertEquals(listOf(CardAsk.Call(call, allowed = true)), chat.calls)
        chat.answer(call, rows(1))
        assertEquals(null, chat.tick(100.0).next)
        chat.tick(1_000.0)
        assertEquals(emptyList(), chat.page.needed)
    }

    @Test
    fun a_read_that_is_declined_stays_unread() {
        val chat = Chat(reads)
        val call = chat.page.needed.single()
        chat.answer(call, CardReply.Asks)
        chat.take(chat.view.decide(call, allow = false))
        assertEquals(listOf<CardHeld>(CardHeld.Declined(call)), chat.view.held)
        assertEquals(emptyList(), chat.page.needed)
        assertEquals(emptyList(), chat.asks)
    }

    @Test
    fun a_mutation_runs_on_a_press_and_the_steps_after_it_wait_for_its_answer() {
        val chat = Chat(writes)
        assertTrue(chat.says("Status idle"))
        chat.press("Close it")
        val (call, allowed) = chat.calls.single()
        assertEquals(false to true, allowed to call.mutation)
        assertEquals<Pair<String, JsonElement>>("github.close_issue" to json("{\"number\": 7}"), call.tool to call.args)
        assertTrue(chat.says("Status loading"))
        assertEquals(1, chat.view.running)

        chat.answer(call, CardReply.Asks)
        assertEquals(0, chat.view.running)
        chat.press("Close it")
        assertEquals(1, chat.asks.size, "neither a second call nor the message while it waits")
        chat.take(chat.view.decide(call, allow = true))
        assertEquals(CardAsk.Call(call, allowed = true), chat.asks[1])
        chat.answer(call, CardReply.Done(json("{\"ok\": true}")))
        assertTrue(chat.says("Status success"))
        assertEquals(listOf<CardAsk>(CardAsk.Send("Closed.")), chat.asks.drop(2))
    }

    @Test
    fun a_mutation_that_is_not_allowed_stops_there() {
        val chat = Chat(writes)
        chat.press("Close it")
        val call = chat.calls.single().call
        chat.answer(call, CardReply.Asks)
        chat.take(chat.view.decide(call, allow = false))
        assertEquals(1, chat.asks.size)
        assertTrue(chat.says("Status error"))
        assertEquals(listOf<CardHeld>(CardHeld.Declined(call)), chat.view.held)
        chat.press("Close it")
        assertEquals(2, chat.calls.size, "a new press asks anew")
    }

    @Test
    fun a_late_answer_to_an_old_question_changes_nothing() {
        val chat = Chat(reads)
        val red = chat.page.needed.single()
        chat.press("Blue")
        val blue = chat.page.needed.single()
        chat.answer(blue, rows(2))
        val before = chat.view
        for (late in listOf(CardReply.Failed("No network."), CardReply.Asks, rows(0))) chat.answer(red, late)
        assertEquals(before, chat.view)
        chat.tick(100.0)
        chat.tick(130.0)
        assertEquals(listOf(blue), chat.page.needed, "it still repeats")
    }

    @Test
    fun two_mutations_at_once_each_keep_the_steps_after_them() {
        val chat = Chat(
            """
            a = Mutation("shop.a", {})
            b = Mutation("shop.b", {})
            root = Card([Button("Do A", Action([@Run(a), @ToAssistant("A is done.")])), Button("Do B", Action([@Run(b), @ToAssistant("B is done.")]))])
            """.trimIndent(),
        )
        chat.press("Do A")
        chat.press("Do B")
        for (call in chat.calls) chat.answer(call.call, CardReply.Done(json("\"ok\"")))
        assertEquals(listOf<CardAsk>(CardAsk.Send("A is done."), CardAsk.Send("B is done.")), chat.asks.drop(2))
    }

    @Test
    fun a_yes_counts_only_for_the_call_that_was_shown() {
        val chat = Chat(writes)
        chat.press("Close it")
        val call = chat.calls.single().call
        chat.answer(call, CardReply.Asks)
        assertEquals(CardOutcome(chat.view), chat.view.decide(call.copy(args = json("{\"number\": 8}")), allow = true))
        assertEquals(listOf<CardAsk>(CardAsk.Call(call, allowed = true)), chat.view.decide(call, allow = true).asks)
    }

    @Test
    fun arguments_too_long_to_read_are_not_whole() {
        val chat = Chat("send = Mutation(\"shop.send\", {text: \"${"word ".repeat(1_000)}\"})\nroot = Card([Button(\"Send\", Action([@Run(send)]))])")
        chat.press("Send")
        val shown = chat.calls.single().call.argsToRead()
        assertEquals(false, shown.whole)
        assertTrue(shown.text.endsWith("(5006 characters in all)"), shown.text.takeLast(40))
    }

    @Test
    fun a_press_that_asks_too_much_calls_no_tool() {
        val chat = Chat(
            "send = Mutation(\"shop.send\", {n: @Count(@Each(@Range(0, 10000), \"a\", @Each(@Range(0, 10000), \"b\", a)))})\n" +
                "root = Card([Button(\"Send\", Action([@Run(send), @ToAssistant(\"Sent\")]))])",
        )
        chat.press("Send")
        assertEquals(emptyList(), chat.asks)
    }
}
