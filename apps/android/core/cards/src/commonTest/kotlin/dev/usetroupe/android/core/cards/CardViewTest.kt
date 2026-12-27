package dev.usetroupe.android.core.cards

import kotlinx.serialization.json.Json
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** What the reader does in a card: fields, forms, buttons, countdowns, dialogs and notices. */
class CardViewTest {
    private val trip = """
        root = Form([Input(${'$'}city, "City", "text", "Where to?", {required: true}), Input(${'$'}nights, "Nights", "number", "", {min: 1, max: 30}), Checkbox(${'$'}sea, "Sea view"), TextArea(${'$'}note, "Note"), Button("Book", @ToAssistant("Book a room"))])
        ${'$'}city = ""
        ${'$'}nights = 2
        ${'$'}sea = false
        ${'$'}note = ""
    """.trimIndent()

    private class Card(val program: String, val whole: Boolean = true) {
        var view = CardView()
        val asks = ArrayList<CardAsk>()

        val page: CardPage get() = CardPage.open(program, "card", view, whole)

        fun fields(form: String? = "form"): List<CardField> =
            (page.all("Input") + page.all("Checkbox") + page.all("TextArea")).mapIndexed { at, element ->
                page.field(element, if (element.name == "Checkbox") "checked" else "value", "$at", form)
            }

        fun field(label: String): CardField = fields().first { it.label == label }

        fun type(label: String, words: String, typed: CardTyped = CardTyped.Text) {
            view = view.apply(CardEdit.Type(field(label).slot, words, typed))
        }

        fun press(label: String, form: CardForm? = null): Boolean {
            val page = page
            val run = page.run(page.one("Button", label), label, plainSends = true) ?: return false
            val outcome = view.press(run, form)
            view = outcome.view
            asks += outcome.asks
            return true
        }
    }

    @Test
    fun a_send_waits_for_its_fields_and_takes_what_they_hold() {
        val card = Card(trip)
        assertNull(card.field("City").problem, "nothing is said before a send")
        card.press("Book", CardForm("form", card.fields()))
        assertEquals("This field is required", card.field("City").problem)
        card.type("City", "Oslo")
        assertNull(card.field("City").problem)
        card.type("Nights", "200", CardTyped.Number)
        card.press("Book", CardForm("form", card.fields()))
        assertEquals("Must be no more than 30", card.field("Nights").problem)
        assertEquals(emptyList(), card.asks)
        card.type("Nights", "3.", CardTyped.Number)
        assertEquals("3.", card.field("Nights").let { card.view.words(it.slot, it.value) }, "the words as they were typed")
        card.view = card.view.apply(CardEdit.Write(card.field("Sea view").slot, CardValue.Bool(true)))
        card.press("Book", CardForm("form", card.fields()))
        val message = "Book a room\n- City: Oslo\n- Nights: 3\n- Sea view: yes"
        assertEquals(listOf<CardAsk>(CardAsk.Send(message)), card.asks)
    }

    @Test
    fun a_control_without_a_name_keeps_its_own_value() {
        val card = Card("root = Form(\"trip\", Buttons([Button(\"Go\")]), [FormControl(\"City\", Input(\"city\", \"Where to?\"))])")
        val input = card.page.all("Input").single()
        val empty = card.page.field(input, "value", "0.1", "form")
        assertEquals(CardSlot.Own("0.1") to null, empty.slot to empty.entry)
        card.view = card.view.apply(CardEdit.Type(empty.slot, "Oslo"))
        assertEquals(CardEntry("city", "Oslo"), card.page.field(input, "value", "0.1", "form").entry)
    }

    @Test
    fun a_password_stays_out_of_the_message() {
        val card = Card("root = Form(\"in\", Buttons([Button(\"Go\")]), [FormControl(\"Secret\", Input(\"pw\", \"\", \"password\"))])")
        fun field() = card.page.field(card.page.all("Input").single(), "value", "0.1", "form")
        card.view = card.view.apply(CardEdit.Type(field().slot, "hunter2"))
        card.press("Go", CardForm("form", listOf(field())))
        assertEquals(listOf<CardAsk>(CardAsk.Send("Go\n- pw: (entered, not sent)")), card.asks)
    }

    @Test
    fun an_action_written_as_an_object_still_runs() {
        val card = Card(
            """
            root = Buttons([Button("Site", {type: "open_url", url: "https://a.test"}), Button("Ask", {type: "continue_conversation", context: "about tea"}), Button("Host", {type: "refund"})])
            """.trimIndent(),
        )
        assertEquals(listOf(true, true, false), listOf("Site", "Ask", "Host").map { card.press(it) }, "one no card can do is off")
        assertEquals(listOf(CardAsk.OpenUrl("https://a.test"), CardAsk.Send("Ask\n\nabout tea")), card.asks)
    }

    @Test
    fun a_button_asks_the_app_for_what_reaches_past_its_card() {
        val card = Card(
            """
            root = Col([Text("n " + ${'$'}n), Button("Ask", @ToAssistant("hi " + ${'$'}n)), Button("Bare"), Button("Both", Action([@Set(${'$'}n, 2), @ToAssistant("two", {id: 4})])), Button("Open", @OpenUrl("https://example.com")), Button("Script", @OpenUrl("javascript:alert(1)")), Button("Copy", @CopyToClipboard("milk")), Button("Off", @Set(${'$'}n, 9), null, null, null, null, true)])
            ${'$'}n = 1
            """.trimIndent(),
        )
        for (label in listOf("Ask", "Bare", "Both", "Open", "Script", "Copy")) assertTrue(card.press(label), label)
        assertEquals(false, card.press("Off"), "a disabled button")
        val asked = listOf(
            CardAsk.Send("hi 1"),
            CardAsk.Send("Bare"),
            CardAsk.Send("two\n\n{\"id\":4}"),
            CardAsk.OpenUrl("https://example.com"),
            CardAsk.Copy("milk"),
        )
        assertEquals(asked, card.asks, "a script address opens nothing")
        assertTrue("n 2" in card.page.shown())
    }

    @Test
    fun a_button_sends_nothing_while_its_reply_still_arrives() {
        val card = Card("root = Col([Text(\"n \" + \$n), Button(\"Ask\", @ToAssistant(\"hi\")), Button(\"Add\", @Set(\$n, \$n + 1))])\n\$n = 1", whole = false)
        assertEquals(false to true, card.press("Ask") to card.press("Add"))
        assertTrue("n 2" in card.page.shown())
    }

    @Test
    fun a_reset_gives_the_first_value_back() {
        val card = Card("root = Col([Text(\"n \" + \$n), Button(\"Add\", @Set(\$n, \$n + 1)), Button(\"Reset\", @Reset(\$n))])\n\$n = 1")
        card.press("Add")
        card.press("Add")
        assertTrue("n 3" in card.page.shown())
        assertEquals(CardValue.Num(1.0), card.page.default("\$n"))
        card.press("Reset")
        assertTrue("n 1" in card.page.shown())
        assertEquals(null, card.view.entered(CardSlot.State("\$n")))
    }

    @Test
    fun a_pressed_item_goes_with_what_is_sent() {
        val page = CardPage.open("root = Col([Button(\"Pick\", @ToAssistant(\"This one\", \"From the list\"))])", "card")
        val run = page.run(page.one("Button", "Pick"), "Pick", plainSends = false, item = mapOf("title" to CardValue.Text("Tent")))!!
        assertEquals(
            listOf<CardAsk>(CardAsk.Send("This one\n\nFrom the list\nSelected item: {\"title\":\"Tent\"}")),
            CardView().press(run).asks,
        )
    }

    @Test
    fun each_item_of_a_loop_keeps_its_own_press() {
        val card = Card("root = Col(@Each([\"S\", \"M\"], \"size\", Button(\"Size \" + size, @Set(\$size, size))))\n\$size = \"S\"")
        card.press("Size M")
        assertEquals(CardValue.Text("M"), card.page.state("\$size"))
    }

    @Test
    fun a_timer_counts_down_while_the_app_ticks_it() {
        val card = Card("root = Timer(\$s, \"Tea\")\n\$s = 90")
        val slot = CardSlot.State("\$s")
        card.view = card.view.apply(CardEdit.Count(slot, 90.0))
        fun tick(now: Double) = card.view.tick(now).also { card.view = it.view }.let { it.changed to it.next }
        assertEquals(false to 101.0, tick(100.0))
        assertEquals(true to 104.0, tick(103.5), "three seconds passed")
        assertEquals(CardValue.Num(87.0), card.page.state("\$s"))
        assertEquals(true to null, tick(300.0), "it stops at nothing")
        assertEquals(CardValue.Num(0.0) to false, card.page.state("\$s") to card.view.counts(slot))
    }

    @Test
    fun a_dialog_opens_over_the_page_and_a_notice_hides_itself() {
        val card = Card(
            """
            root = Stack([Button("Details", Action([@Set(${'$'}open, true)])), Button("Save", Action([@Set(${'$'}saved, true)])), Modal("More", ${'$'}open, [TextContent("Inside")]), Callout("success", "Saved", "It is saved.", ${'$'}saved)])
            ${'$'}open = false
            ${'$'}saved = false
            """.trimIndent(),
        )
        assertTrue(!card.page.broken, "${card.page.problems}")
        card.press("Details")
        assertEquals(card.program, card.view.over)
        card.view = card.view.apply(CardEdit.Away)
        assertNull(card.view.over)
        card.press("Save")
        assertEquals(CardValue.Bool(true), card.page.state("\$saved"))
        val first = card.view.tick(10.0)
        assertEquals(13.0, first.next)
        card.view = first.view.tick(13.0).view
        assertEquals(CardValue.Bool(false), card.page.state("\$saved"))
    }

    @Test
    fun a_tab_stays_open_and_touches_nothing_else() {
        val view = CardView().apply(CardEdit.Open("tabs", 2)).apply(CardEdit.Open("more", null))
        assertEquals(listOf(2, null, 1), listOf(view.pick("tabs", 0), view.pick("more", 0), view.pick("other", 1)))
        assertEquals(false, view.touched)
    }

    @Test
    fun a_card_reads_as_the_list_its_names_come_from() {
        for ((program, list) in listOf(
            "root = Card([CardHeader(\"Report\")], \"sunk\")" to CardList.Report,
            "root = Card([Title(\"Tool\")], \"soft\")" to CardList.Tool,
            "root = Table([Col(\"Name\", [\"a\"])])" to CardList.Report,
            "root = Table([\"Name\", \"Count\"], [[\"a|b\", 3], [Badge(\"New\"), 4]])" to CardList.Tool,
        )) {
            val page = CardPage.open(program, "card")
            assertEquals(list to false, page.list to page.broken, "$program ${page.problems}")
        }
        // `Slice` is a component of a report and a function of both.
        val page = CardPage.open("root = Col([Text(\"Kept\"), Text(@Slice(\"abc\", 0, 1)), Rocket()])", "card")
        assertEquals(CardList.Tool to listOf("Kept", "a"), page.list to page.shown())
    }

    @Test
    fun an_unknown_component_leaves_the_rest_and_says_so() {
        val page = CardPage.open("root = Stack([TextContent(\"Known part\"), Rocket(\"to the moon\")])", "card")
        assertEquals(listOf("Known part"), page.shown())
        assertTrue(page.broken)
        assertNull(CardPage.open("this is not a program", "card").root)
    }

    /** The app may be stopped between two presses. */
    @Test
    fun a_view_that_was_kept_goes_on_where_it_was() {
        val card = Card(
            """
            issues = Query("github.list", {n: 1.5}, {rows: []}, 60)
            close = Mutation("github.close", {number: ${'$'}n})
            root = Card([Input("a"), Button("Close", Action([@Run(close), @Set(${'$'}n, @Count(issues.rows) + 1), @ToAssistant("Closed " + "it", {a: [1, null]})])), Text("n " + ${'$'}n)])
            ${'$'}n = 0.1
            """.trimIndent(),
        )
        card.view = card.view.answer(card.page.needed.single(), CardReply.Done(json("{\"rows\": [1, 2], \"at\": 1e300}"))).view
        card.view = card.view.apply(CardEdit.Type(CardSlot.Own("0.1"), "Oslo")).apply(CardEdit.Open("tabs", null)).apply(CardEdit.Count(CardSlot.State("\$x"), 5.0))
        card.press("Close")
        val kept = Json.decodeFromString(CardView.serializer(), Json.encodeToString(CardView.serializer(), card.view))
        assertEquals(card.view, kept)
        val call = (card.asks.single() as CardAsk.Call).call
        val after = kept.answer(call, CardReply.Done(json("null")))
        assertEquals(listOf<CardAsk>(CardAsk.Send("Closed it\n\n{\"a\":[1,null]}")), after.asks)
        assertTrue("n 3" in CardPage.open(card.program, "card", after.view).shown())
    }
}
