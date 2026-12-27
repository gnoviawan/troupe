package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardPlan
import dev.usetroupe.android.core.cards.CardProblem
import dev.usetroupe.android.core.cards.CardValue
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/** What a param takes: the part of JSON Schema that the libraries use. */
internal sealed class Schema(json: Map<String, JsonElement>) {
    /** Stands in for an invalid value. */
    val default: CardValue? = json["default"]?.let { CardValue.of(it) }

    /** For signatures: `string`, `"x"|"y"`, a component's name. */
    val typeName: String? = refName(json) ?: literals(json)?.joinToString("|") ?: scalar(json) ?: json["type"].text()

    /** What a component in its place is told to be instead. Null when a component may stand here. */
    val instead: String? =
        json["type"].text() ?: if ("enum" in json || "const" in json) "a literal value" else null

    /** Takes components, or one of several shapes: only data where a component belongs is refused. */
    class Slot(json: Map<String, JsonElement>) : Schema(json) {
        val refs: List<String?> = (json["anyOf"] ?: json["oneOf"])?.let { options ->
            (options as? JsonArray).orEmpty().map { refName(it.fields()) }
        } ?: listOf(refName(json))
    }

    class Fields(json: Map<String, JsonElement>) : Schema(json) {
        val properties: Map<String, Schema> = json["properties"].fields().mapValues { of(it.value) }
        val required: List<String> = (json["required"] as? JsonArray).orEmpty().mapNotNull { it.text() }
    }

    class Items(json: Map<String, JsonElement>) : Schema(json) {
        val item: Schema? = json["items"]?.takeIf { it is JsonObject }?.let { of(it) }
    }

    /** One of these literals. */
    class OneOf(json: Map<String, JsonElement>, val values: List<CardValue>, val shown: String) : Schema(json)

    class Scalar(json: Map<String, JsonElement>, val type: String) : Schema(json)

    class Any(json: Map<String, JsonElement>) : Schema(json)

    companion object {
        fun of(element: JsonElement): Schema {
            val json = element.fields()
            val literals = literals(json)
            val scalar = scalar(json)
            return when {
                COMPOSITE.any { it in json } -> Slot(json)
                json["type"].text() == "object" -> Fields(json)
                json["type"].text() == "array" -> Items(json)
                literals != null -> OneOf(json, literals.map { CardValue.of(it) }, literals.joinToString(", "))
                scalar != null -> Scalar(json, scalar)
                else -> Any(json)
            }
        }
    }
}

private val COMPOSITE = listOf("\$ref", "anyOf", "oneOf", "allOf")

private fun refName(json: Map<String, JsonElement>): String? = json["\$ref"].text()?.substringAfterLast('/')

private fun literals(json: Map<String, JsonElement>): List<JsonElement>? =
    (json["enum"] as? JsonArray) ?: json["const"]?.let { listOf(it) }

private fun scalar(json: Map<String, JsonElement>): String? = when (json["type"].text()) {
    "string" -> "string"
    "number", "integer" -> "number"
    "boolean" -> "boolean"
    else -> null
}

/** What checking a value gave. */
internal sealed interface Checked {
    data object Same : Checked

    class Changed(val value: CardValue) : Checked

    data object Invalid : Checked
}

/** What a param or a field with an invalid value holds instead. */
internal sealed interface Instead {
    class Value(val value: CardValue) : Instead

    /** Left out. */
    data object Nothing : Instead

    /** It is required, so its parent is invalid too. */
    data object Refused : Instead
}

internal fun instead(required: Boolean, default: CardValue?): Instead = when {
    default != null -> Instead.Value(default)
    required -> Instead.Refused
    else -> Instead.Nothing
}

/** The problems found so far, each with the statement being worked on. */
internal class Report(
    /** The text may still grow: a literal can become another, and a field can still come. */
    val partial: Boolean = false,
) {
    val problems = ArrayList<CardProblem>()

    /** How many there were. A hostile program can have more than are kept. */
    var count = 0
        private set

    var statement: String? = null

    /** Runs [work] with the problems it finds named after [name]. */
    inline fun <T> within(name: String?, work: () -> T): T {
        val before = statement
        statement = name
        return work().also { statement = before }
    }

    fun add(code: String, message: String, component: String, path: String = "", hint: String? = null, warning: Boolean = false) {
        count++
        if (problems.size >= MOST) return
        problems += CardProblem(
            code = code,
            message = message,
            statement = statement,
            component = component,
            path = path.ifEmpty { null },
            hint = hint,
            warning = warning,
        )
    }

}

/** The most problems kept of one program, for a hostile one has a million. */
internal const val MOST = 200

/** JavaScript's `typeof`, with a list as an array. */
private fun typeOf(value: CardValue): String = when (value) {
    is CardValue.Text -> "string"
    is CardValue.Num -> "number"
    is CardValue.Bool -> "boolean"
    is CardValue.Items -> "array"
    else -> "object"
}

/** Checks [value] against [schema] (spec 8.2, 8.4), reporting everything that is wrong with it. */
internal fun check(value: CardValue, schema: Schema, component: String, path: String, library: Library, report: Report): Checked {
    fun mismatch(expected: String, actual: String): Checked {
        report.add("type-mismatch", "field \"$path\" expects $expected but got $actual", component, path)
        return Checked.Invalid
    }
    if (value == CardValue.Null || value is CardValue.Unresolved) return Checked.Same
    if (value is CardElement) {
        // Its own props are checked where it is built.
        val instead = schema.instead
        return if (schema is Schema.Slot || instead == null) Checked.Same else mismatch(instead, "component \"${value.name}\"")
    }
    return when (schema) {
        is Schema.Any -> Checked.Same
        is Schema.Slot -> if (schema.refs.isNotEmpty() && schema.refs.all { it != null && it in library.components }) {
            mismatch(schema.refs.joinToString(" | "), if (value is CardValue.Fields) "plain object" else typeOf(value))
        } else {
            Checked.Same
        }
        is Schema.Fields -> when (value) {
            is CardValue.Fields -> checkFields(value, schema, component, path, library, report)
            is CardPlan, is CardValue.Bind -> Checked.Same
            else -> mismatch("object", typeOf(value))
        }
        is Schema.Items -> when (value) {
            is CardValue.Items -> checkItems(value, schema, component, path, library, report)
            else -> mismatch("array", typeOf(value))
        }
        is Schema.OneOf -> {
            val literal = value is CardValue.Text || value is CardValue.Num || value is CardValue.Bool
            // It waits for the end of the text, as half a word may still grow into one of them.
            if (report.partial || !literal || value in schema.values) Checked.Same else mismatch("one of [${schema.shown}]", value.jsonText())
        }
        is Schema.Scalar -> if (schema.type == typeOf(value)) Checked.Same else mismatch(schema.type, typeOf(value))
    }
}

private fun checkFields(value: CardValue.Fields, schema: Schema.Fields, component: String, path: String, library: Library, report: Report): Checked {
    var changed: LinkedHashMap<String, CardValue>? = null
    fun change(): LinkedHashMap<String, CardValue> = changed ?: LinkedHashMap(value.fields).also { changed = it }
    var invalid = false
    if (!report.partial) {
        for (key in schema.required) {
            val given = value[key]
            if (given != null && given != CardValue.Null) continue
            val default = schema.properties[key]?.default
            if (default != null) {
                change()[key] = default
                continue
            }
            if (given != null) {
                report.add("null-required", "required field \"$path/$key\" cannot be null", component, "$path/$key")
            } else {
                report.add("missing-required", "missing required field \"$path/$key\"", component, "$path/$key")
            }
            invalid = true
        }
    }
    for ((key, sub) in schema.properties) {
        val item = value[key] ?: continue
        when (val checked = check(item, sub, component, "$path/$key", library, report)) {
            Checked.Same -> {}
            is Checked.Changed -> change()[key] = checked.value
            Checked.Invalid -> when (val other = instead(key in schema.required, sub.default)) {
                is Instead.Value -> change()[key] = other.value
                Instead.Nothing -> change().remove(key)
                Instead.Refused -> invalid = true
            }
        }
    }
    val fields = changed
    return if (invalid) Checked.Invalid else if (fields == null) Checked.Same else Checked.Changed(CardValue.Fields(fields))
}

private fun checkItems(value: CardValue.Items, schema: Schema.Items, component: String, path: String, library: Library, report: Report): Checked {
    val item = schema.item ?: return Checked.Same
    if (item is Schema.Any) return Checked.Same
    var changed: ArrayList<CardValue>? = null
    value.items.forEachIndexed { at, given ->
        val checked = check(given, item, component, "$path/$at", library, report)
        if (checked != Checked.Same && changed == null) changed = ArrayList(value.items.subList(0, at))
        when (checked) {
            Checked.Same -> changed?.add(given)
            is Checked.Changed -> changed?.add(checked.value)
            Checked.Invalid -> {}
        }
    }
    return changed?.let { Checked.Changed(CardValue.Items(it)) } ?: Checked.Same
}
