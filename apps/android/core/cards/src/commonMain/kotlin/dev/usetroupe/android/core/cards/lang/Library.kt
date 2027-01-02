package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardList
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** One param of a component, a function or an action. Args are given by position. */
internal class Param(
    val name: String,
    val required: Boolean = false,
    val schema: Schema? = null,
    /** Takes a `$name` two ways: a control writes it back. */
    val bindable: Boolean = false,
)

internal class Component(val name: String, val params: List<Param>) {
    val byName: Map<String, Param> = params.associateBy { it.name }
    val signature: String by lazy { signature(name, params) }
}

/** A call the evaluator knows: a built-in, or a function or action of the library. */
internal class CallDef(
    val name: String,
    val action: Boolean,
    val params: List<Param>,
    val builtin: Boolean,
    /** Reads its args before they are worked out. */
    val lazy: Boolean = false,
    /** A library call's params as one object, and its result. */
    val paramsSchema: Schema.Fields? = null,
    val returns: Schema? = null,
) {
    val signature: String by lazy { signature(name, params) }
}

/** `Name(a*: string, b: "x"|"y")`, the required params starred. */
private fun signature(name: String, params: List<Param>): String = params.joinToString(", ", "$name(", ")") { param ->
    val marked = if (param.required) "${param.name}*" else param.name
    param.schema?.typeName?.let { "$marked: $it" } ?: marked
}

private fun builtin(name: String, action: Boolean, vararg params: String): Pair<String, CallDef> =
    name to CallDef(name, action, params.map { Param(it) }, builtin = true, lazy = name in LAZY)

private val LAZY = setOf("Each", "Run", "Set", "Reset", "Action")

private val BUILTINS: Map<String, CallDef> = mapOf(
    builtin("Count", false, "array"),
    builtin("First", false, "array"),
    builtin("Last", false, "array"),
    builtin("Sum", false, "numbers"),
    builtin("Avg", false, "numbers"),
    builtin("Min", false, "numbers"),
    builtin("Max", false, "numbers"),
    builtin("Sort", false, "array", "field", "direction"),
    builtin("Filter", false, "array", "field", "operator", "value"),
    builtin("Round", false, "number", "decimals"),
    builtin("Abs", false, "number"),
    builtin("Floor", false, "number"),
    builtin("Ceil", false, "number"),
    builtin("Each", false, "array", "varName", "template"),
    builtin("Run", true, "ref"),
    builtin("ToAssistant", true, "message", "context"),
    builtin("OpenUrl", true, "url"),
    builtin("Set", true, "variable", "value"),
    builtin("Reset", true, "variable"),
    builtin("Action", true, "steps"),
)

internal fun isBuiltin(name: String): Boolean = name in BUILTINS

/** `Query` and `Mutation` are statements of their own. */
internal fun isReserved(name: String): Boolean = name == "Query" || name == "Mutation"

/** What a program may call. */
internal class Library(
    /** The component that a program without a `root` starts at. */
    val root: String?,
    val components: Map<String, Component>,
    private val calls: Map<String, CallDef>,
) {
    /** Every component by name, for the agent that named another one. */
    val available: String by lazy { "Available components: ${components.keys.joinToString(", ")}" }

    fun component(name: String): Component? = components[name]

    fun call(name: String): CallDef? = calls[name]

    /** With the calls of [other] too. A component keeps its name, as a call is read before one. */
    fun plus(other: Library): Library = Library(root, components, calls + other.calls.filterKeys { it !in components })

    companion object {
        private val tool: Library by lazy { read(TOOL_JSON) }

        // The published list has the built-ins alone. An agent that knows the others uses them here too.
        private val report: Library by lazy { read(LIBRARY_JSON).plus(tool) }

        fun of(list: CardList): Library = when (list) {
            CardList.Report -> report
            CardList.Tool -> tool
        }

        /** From a LibrarySpec (spec prompt.md 2). Its keys are in positional order. */
        fun read(text: String): Library {
            val spec = Json.parseToJsonElement(text).fields()
            val schema = spec["schema"].fields()
            val names = schema["properties"].fields().keys
            val defs = schema["\$defs"].fields()
            // An action's shape or a named prop type is data, never a component.
            val shapes = defs.filterKeys { it !in names }.mapKeys { (name, _) -> "#/\$defs/$name" }
            val signatures = spec["components"].fields()
            val components = defs.filterKeys { it in names }.mapValues { (name, def) ->
                val signature = signatures[name].fields()["signature"].text().orEmpty()
                val bound = BINDING.findAll(signature).map { it.groupValues[1] }.toSet()
                Component(name, params(def, shapes, bound))
            }
            fun calls(kind: String, action: Boolean) = schema[kind].fields().mapValues { (name, def) ->
                val params = def.fields()["params"]
                CallDef(
                    name,
                    action,
                    params(params, shapes),
                    builtin = false,
                    paramsSchema = params?.let { Schema.of(it) as? Schema.Fields },
                    returns = def.fields()["returns"]?.let { Schema.of(it) },
                )
            }
            return Library(spec["root"].text(), components, BUILTINS + calls("functions", false) + calls("actions", true))
        }
    }
}

private val BINDING = Regex("([A-Za-z0-9_]+)\\??: \\\$binding<")

internal fun JsonElement?.fields(): Map<String, JsonElement> = this as? JsonObject ?: emptyMap()

internal fun JsonElement?.text(): String? = (this as? JsonPrimitive)?.takeIf { it.isString }?.content

private fun params(def: JsonElement?, shapes: Map<String, JsonElement>, bound: Set<String> = emptySet()): List<Param> {
    val required = (def.fields()["required"] as? JsonArray).orEmpty().mapNotNull { it.text() }
    return def.fields()["properties"].fields().map { (name, schema) ->
        Param(name, name in required, Schema.of(inline(schema, shapes, emptyList())), name in bound)
    }
}

/**
 * A `$ref` to a shape becomes that shape with the keys beside the `$ref`, so that it is checked in
 * place. A shape that refers to itself keeps the `$ref` inside its own body.
 */
private fun inline(node: JsonElement, shapes: Map<String, JsonElement>, inside: List<String>): JsonElement = when (node) {
    is JsonObject -> {
        val ref = node["\$ref"].text()
        val shape = shapes[ref]
        when {
            ref == null -> JsonObject(node.mapValues { inline(it.value, shapes, inside) })
            shape == null || ref in inside -> node
            else -> JsonObject(inline(shape, shapes, inside + ref).fields() + (node - "\$ref"))
        }
    }
    is JsonArray -> JsonArray(node.map { inline(it, shapes, inside) })
    else -> node
}
