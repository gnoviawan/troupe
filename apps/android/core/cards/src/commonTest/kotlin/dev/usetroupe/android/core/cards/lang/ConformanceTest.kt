package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardPlan
import dev.usetroupe.android.core.cards.CardProblem
import dev.usetroupe.android.core.cards.CardStep
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.CardWrite
import dev.usetroupe.android.core.cards.at
import dev.usetroupe.android.core.cards.close
import dev.usetroupe.android.core.cards.fixtureFiles
import dev.usetroupe.android.core.cards.forms.problemOf
import dev.usetroupe.android.core.cards.items
import dev.usetroupe.android.core.cards.json
import dev.usetroupe.android.core.cards.readFixture
import dev.usetroupe.android.core.cards.string
import dev.usetroupe.android.core.cards.words
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The language's published fixtures (`fixtures/openui-1.0`, whose README has the rules). */
class ConformanceTest {
    private val folder = "openui-1.0"
    private val library = Library.read(readFixture("$folder/library.json"))

    private fun cases(file: String): List<String> =
        fixtureFiles().filter { it.startsWith("$folder/") && it.endsWith("/$file") }.map { it.substringBeforeLast('/') }.sorted()

    private fun report(total: Int, wrong: List<String>) = assertTrue(wrong.isEmpty(), "${wrong.size} of $total differ:\n${wrong.joinToString("\n")}")

    /** The page with its state at the defaults and no query back yet. */
    private fun runtime(program: Program) = Runtime(program, ::upper)

    private fun upper(name: String, args: Map<String, CardValue>, budget: Budget): CardValue =
        if (name == "Upper") CardValue.Text(args["text"]?.words().orEmpty().uppercase()) else throw CardFault("unknown $name in ${budget.spent}")

    private fun summary(value: CardValue, eval: Eval): JsonElement = when (value) {
        is CardValue.Items -> JsonArray(value.items.map { summary(it, eval) })
        is CardValue.Fields -> JsonObject(value.fields.mapValues { summary(it.value, eval) })
        is CardElement -> buildJsonObject {
            put("type", JsonPrimitive(value.name))
            put("props", JsonObject(value.props.mapValues { summary(it.value, eval) }.filterValues { it != JsonNull }))
        }
        is CardPlan -> JsonObject(mapOf("actions" to JsonArray(value.steps.map { summary(it, eval) })))
        else -> value.toJson()
    }

    private fun summary(step: CardStep, eval: Eval): JsonElement {
        fun action(name: String, vararg args: JsonElement) =
            JsonObject(mapOf("action" to JsonPrimitive(name), "args" to JsonArray(args.toList())))
        return when (step) {
            is CardStep.ToAssistant ->
                action("ToAssistant", *listOfNotNull(JsonPrimitive(step.message), step.context?.let { summary(it, eval) }).toTypedArray())
            is CardStep.OpenUrl -> action("OpenUrl", JsonPrimitive(step.url))
            is CardStep.Set -> action("Set", JsonPrimitive(step.target), summary(eval.eval(step.value, draws = false), eval))
            is CardStep.Reset -> action("Reset", *step.targets.map { JsonPrimitive(it) }.toTypedArray())
            is CardStep.Run -> action("Run", JsonPrimitive(step.statement))
            is CardStep.Custom -> {
                val names = library.call(step.name)?.params?.map { it.name } ?: step.params.keys
                action(step.name, *names.map { name -> step.params[name]?.let { summary(it, eval) } ?: JsonNull }.toTypedArray())
            }
        }
    }

    private fun problem(of: CardProblem): JsonObject = JsonObject(
        mapOf(
            "source" to JsonPrimitive(of.source.name.lowercase()),
            "code" to JsonPrimitive(of.code),
            "statementId" to JsonPrimitive(of.statement),
            "component" to JsonPrimitive(of.component),
            "path" to JsonPrimitive(of.path),
            "message" to JsonPrimitive(of.message),
            "hint" to JsonPrimitive(of.hint),
        ),
    )

    /** Each expected entry stands for an actual one that agrees on the keys it lists. */
    private fun claims(expected: List<JsonElement>, actual: List<JsonObject>): Boolean {
        val left = actual.toMutableList()
        return expected.map { it.jsonObject }.sortedByDescending { it.size }.all { entry ->
            val at = left.indexOfFirst { given -> entry.all { (name, value) -> close(value, given[name]) } }
            if (at >= 0) left.removeAt(at)
            at >= 0
        }
    }

    private fun differences(expected: JsonElement, text: String): List<String> {
        val program = Program.parse(text, library)
        val runtime = runtime(program)
        val (tree, found) = runtime.tree()
        val root = tree?.let { summary(it, Eval(library, runtime)) } ?: JsonNull
        val problems = (program.problems + found).map(::problem)
        val state = JsonObject(program.state.mapValues { it.value.toJson() })
        fun names(of: String) = expected.at(of).items().map { it.string() }.toSet()
        return buildList {
            fun check(name: String, same: Boolean, got: Any) {
                if (!same) add("$name: expected ${expected.at(name)}, got $got")
            }
            check("root", close(expected.at("root"), root), root)
            val errors = expected.at("errors").items()
            check("errors", errors.size == problems.size && claims(errors, problems), problems)
            check("unresolved", names("unresolved") == program.unresolved.toSet<String?>(), program.unresolved)
            check("orphans", names("orphans") == program.orphans.toSet<String?>(), program.orphans)
            check("incomplete", expected.at("incomplete") == JsonPrimitive(program.incomplete), program.incomplete)
            expected.at("state")?.let { check("state", close(it, state), state) }
            expected.at("errorObjects")?.let { check("errorObjects", claims(it.items(), problems), problems) }
        }
    }

    @Test
    fun every_program_gives_its_recorded_result() {
        val cases = cases("expected.json").filterNot { "$it/patch.oui" in fixtureFiles() }
        val wrong = cases.mapNotNull { case ->
            val chunks = if ("$case/chunks.json" in fixtureFiles()) json(readFixture("$case/chunks.json")).items().joinToString("") { it.string()!! } else null
            val differences = differences(json(readFixture("$case/expected.json")), chunks ?: readFixture("$case/input.oui"))
            if (differences.isEmpty()) null else "$case\n  ${differences.joinToString("\n  ")}"
        }
        assertEquals(53, cases.size, "programs run")
        report(cases.size, wrong)
    }

    @Test
    fun every_rule_gives_its_recorded_answer() {
        val cases = cases("validation.json").flatMap { json(readFixture("$it/validation.json")).at("cases").items() }
        val wrong = cases.mapNotNull { case ->
            val problem = problemOf(CardValue.of(case.at("value")!!), CardValue.of(case.at("rules")!!))
            "$case: got $problem".takeIf { JsonPrimitive(problem == null) != case.at("valid") }
        }
        assertEquals(19, cases.size, "values checked")
        report(cases.size, wrong)
    }

    /** An app around a program: it answers each call at once and keeps what the card asks of it. */
    private inner class App(text: String) {
        val program = Program.parse(text, library)
        val tools = HashMap<String, JsonElement>()
        val calls = ArrayList<JsonElement>()
        val events = ArrayList<JsonObject>()
        private var kept = emptyMap<String, CardValue>()
        private val reads = HashMap<String, Pair<Fetch, CardValue>>()
        private val writes = HashMap<String, CardWrite>()

        private fun call(fetch: Fetch): CardValue? {
            val answer = tools[fetch.tool] ?: return null
            calls += JsonObject(mapOf("tool" to JsonPrimitive(fetch.tool), "args" to fetch.args))
            return CardValue.of(answer)
        }

        fun open(): Runtime {
            val runtime = Runtime(program, ::upper, kept, reads.mapValues { it.value.second }, writes)
            val queue = ArrayDeque(runtime.reads())
            while (queue.isNotEmpty()) {
                val fetch = queue.removeFirst()
                val held = reads[fetch.statement]?.takeIf { it.first == fetch }?.second
                val value = held ?: call(fetch) ?: continue
                reads[fetch.statement] = fetch to value
                queue += runtime.deliver(fetch, value)
            }
            return runtime
        }

        fun find(id: String): CardElement? {
            fun walk(value: CardValue): CardElement? = when {
                value is CardElement -> if (value.statement == id) value else value.props.values.firstNotNullOfOrNull(::walk)
                value is CardValue.Items -> value.items.firstNotNullOfOrNull(::walk)
                else -> null
            }
            return open().tree().first?.let(::walk)
        }

        fun type(name: String, text: String) {
            kept = kept + (name to CardValue.Text(text))
            open()
        }

        fun run(steps: List<CardStep>) {
            val runtime = open()
            val ran = runtime.run(steps)
            kept = runtime.changed()
            for (step in ran.asks) events += event(step)
            reads -= ran.again
            val call = ran.call ?: return
            val answer = call(call)
            writes[call.statement] = if (answer == null) CardWrite.Failed("no such tool") else CardWrite.Done(answer)
            if (answer != null) run(ran.rest)
        }

        private fun event(step: CardStep): JsonObject {
            val (type, message, params) = when (step) {
                is CardStep.ToAssistant -> Triple("continue_conversation", step.message, step.context?.let { mapOf("context" to it) }.orEmpty())
                is CardStep.OpenUrl -> Triple("open_url", "", mapOf("url" to CardValue.Text(step.url)))
                is CardStep.Custom -> Triple(step.name, "", step.params)
                else -> error("$step is not for the app")
            }
            return JsonObject(
                mapOf(
                    "type" to JsonPrimitive(type),
                    "humanFriendlyMessage" to JsonPrimitive(message),
                    "params" to JsonObject(params.mapValues { it.value.toJson() }),
                ),
            )
        }

        fun state(name: String): JsonElement = open().state(name).toJson()
    }

    private fun play(case: String): List<String> {
        val recorded = json(readFixture("$case/interactions.json"))
        val app = App(readFixture("$case/input.oui"))
        val steps = recorded.at("interactions").items()
        for (step in steps.takeWhile { it.at("tool") != null }) app.tools[step.at("tool").string()!!] = step.at("result")!!
        app.open()
        for (step in steps) {
            val typed = step.at("type").items().map { it.string()!! }
            if (step.at("tool") != null) {
                app.tools[step.at("tool").string()!!] = step.at("result")!!
            } else {
                val id = typed.firstOrNull() ?: step.at("click").string()!!
                val element = app.find(id) ?: return listOf("nothing is drawn for $id")
                if (typed.isEmpty()) {
                    app.run((element["action"] as? CardPlan)?.steps ?: listOf(CardStep.ToAssistant(element.words("label"))))
                } else {
                    (element["value"] as? CardValue.Bind)?.let { app.type(it.name, typed[1]) }
                }
            }
        }
        val expected = recorded.at("expected")
        return buildList {
            // A card keeps its fields by their place and writes them into the message, so there is no `formState`.
            val events = expected.at("events").items().map { JsonObject(it.jsonObject - "formState" - "formName") }
            val same = events.size == app.events.size && events.indices.all { at -> events[at].all { (name, value) -> close(value, app.events[at][name]) } }
            if (!same) add("events: expected $events, got ${app.events}")
            for ((name, value) in (expected.at("state") as? JsonObject).orEmpty()) {
                if (!close(value, app.state(name))) add("state $name: expected $value, got ${app.state(name)}")
            }
            expected.at("toolCalls")?.let { if (!close(it, JsonArray(app.calls))) add("toolCalls: expected $it, got ${app.calls}") }
        }
    }

    @Test
    fun every_press_does_what_was_recorded() {
        val cases = cases("interactions.json")
        assertEquals(12, cases.size, "interactions run")
        report(cases.size, cases.mapNotNull { case -> play(case).takeIf { it.isNotEmpty() }?.let { "$case\n  ${it.joinToString("\n  ")}" } })
    }
}
