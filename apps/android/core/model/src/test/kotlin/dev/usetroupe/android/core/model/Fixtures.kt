package dev.usetroupe.android.core.model

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import java.io.File

/**
 * The recorded frames of `crates/troupe-protocol/fixtures`, read the way
 * `src/fixtures_tests.rs` reads them: a file's live frames by label, plus the
 * `handwritten.json` entries whose `file` names it.
 */
object Fixtures {
    private val dir: File by lazy {
        val path = System.getProperty("troupe.fixtures")
            ?: error("system property troupe.fixtures is not set (see core/model/build.gradle.kts)")
        File(path).also { check(it.isDirectory) { "fixtures directory $it does not exist" } }
    }

    private val handwritten: List<JsonObject> by lazy {
        parse("handwritten.json").jsonArray.map { it.jsonObject }
    }

    private val cache = HashMap<String, Map<String, JsonElement>>()

    /** Every frame of [file] by label, live and hand-written. */
    fun frames(file: String): Map<String, JsonElement> = cache.getOrPut(file) {
        val merged = LinkedHashMap(parse(file).jsonObject)
        for (entry in handwritten) {
            if (entry.getValue("file").jsonPrimitive.content != file) continue
            val name = entry.getValue("name").jsonPrimitive.content
            check(merged.put(name, entry.getValue("frame")) == null) { "$file $name is both live and hand-written" }
        }
        merged
    }

    fun frame(file: String, label: String): JsonElement =
        frames(file)[label] ?: error("no fixture $label in $file")

    private fun parse(file: String): JsonElement = Json.parseToJsonElement(File(dir, file).readText())
}

const val REQUESTS = "ws-request.json"
const val REPLIES = "ws-reply.json"
const val EVENTS = "ws-event.json"
const val FRAMES = "ws-frame.json"
const val WATCHES = "ws-watch.json"

/**
 * [element] without `null`-valued object keys. The host writes some optional fields as
 * explicit `null` (serde `Option` without a skip) and this model writes none, so a typed
 * round trip is compared on this view. Envelopes are compared exactly.
 */
fun withoutNulls(element: JsonElement): JsonElement = when (element) {
    is JsonObject -> JsonObject(element.filterValues { it != JsonNull }.mapValues { withoutNulls(it.value) })
    is JsonArray -> JsonArray(element.map(::withoutNulls))
    else -> element
}

fun assertSameJson(label: String, expected: JsonElement, actual: JsonElement) {
    assertEquals("$label changed on the round trip", expected, actual)
}

fun assertSamePayload(label: String, expected: JsonElement, actual: JsonElement) {
    assertEquals("$label payload changed on the typed round trip", withoutNulls(expected), withoutNulls(actual))
}
