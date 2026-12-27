package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.lang.toJson
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull
import kotlin.math.abs
import kotlin.test.fail

internal fun json(text: String): JsonElement = Json.parseToJsonElement(text)

internal fun JsonElement?.at(name: String): JsonElement? = (this as? JsonObject)?.get(name)

internal fun JsonElement?.items(): List<JsonElement> = (this as? JsonArray).orEmpty()

internal fun JsonElement?.string(): String? = (this as? JsonPrimitive)?.takeIf { it.isString }?.content

/** Equal, with numbers to twelve digits: the last bits of a power differ between engines. */
internal fun close(a: JsonElement?, b: JsonElement?): Boolean = when {
    a is JsonObject && b is JsonObject -> a.size == b.size && a.all { (name, value) -> name in b && close(value, b[name]) }
    a is JsonArray && b is JsonArray -> a.size == b.size && a.indices.all { close(a[it], b[it]) }
    a is JsonPrimitive && b is JsonPrimitive && !a.isString && !b.isString -> {
        val x = a.doubleOrNull
        val y = b.doubleOrNull
        if (x != null && y != null) abs(x - y) <= 1e-12 * maxOf(abs(x), abs(y)) else a == b
    }
    else -> (a ?: JsonNull) == (b ?: JsonNull)
}

internal fun assertJson(expected: String, actual: CardValue, about: String = "") {
    if (!close(json(expected), actual.toJson())) fail("$about expected $expected, got ${actual.toJson()}")
}

/** The words the card shows, in order: every text and number in the tree. */
internal fun CardPage.shown(): List<String> {
    val out = ArrayList<String>()
    fun walk(value: CardValue) {
        when (value) {
            is CardElement -> value.props.values.forEach(::walk)
            is CardValue.Items -> value.items.forEach(::walk)
            is CardValue.Fields -> value.fields.values.forEach(::walk)
            is CardValue.Bind -> walk(state(value.name))
            else -> value.words().takeIf { it.isNotEmpty() }?.let(out::add)
        }
    }
    root?.let(::walk)
    return out
}

/** The components of this name in the tree, in order. */
internal fun CardPage.all(name: String): List<CardElement> {
    val out = ArrayList<CardElement>()
    fun walk(value: CardValue) {
        when (value) {
            is CardElement -> {
                if (value.name == name) out += value
                value.props.values.forEach(::walk)
            }
            is CardValue.Items -> value.items.forEach(::walk)
            else -> {}
        }
    }
    root?.let(::walk)
    return out
}

internal fun CardPage.one(name: String, label: String): CardElement =
    all(name).firstOrNull { it.words("label") == label } ?: fail("no $name $label in ${shown()}")
