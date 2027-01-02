package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.model.Connector
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * The connector list as the host stores it: `{_version, data: [...]}`, or a bare array from an old
 * writer (`src-tauri/src/web/mcp_registry.rs`). Every change goes over [data], so an entry or a
 * field this app cannot read is written back as it was.
 */
internal class StoredConnectors private constructor(private val envelope: JsonObject?, val data: List<JsonElement>) {
    /**
     * What the screens show and a chat gets. The first entry with an id wins, and the ids the
     * canvas once registered for itself are skipped, as every other client does.
     */
    val connectors: List<Connector> =
        data.mapNotNull(Connector::parse).distinctBy { it.id }.filterNot { it.id.startsWith(CANVAS_PREFIX) }

    fun with(data: List<JsonElement>): StoredConnectors = StoredConnectors(envelope, data)

    /** The value to store. Holds secrets. */
    fun value(): JsonElement = JsonArray(data).let { list ->
        if (envelope == null) list else JsonObject(mapOf("_version" to JsonPrimitive(1)) + envelope + ("data" to list))
    }

    override fun toString(): String = "StoredConnectors(${data.size})"

    companion object {
        private const val CANVAS_PREFIX = "canvas-mcp-"

        val Empty: StoredConnectors = StoredConnectors(JsonObject(emptyMap()), emptyList())

        /** The list in [value], or null when it is not one: then nothing may be written over it. */
        fun parse(value: JsonElement?): StoredConnectors? = when (value) {
            null, JsonNull -> Empty
            is JsonArray -> StoredConnectors(null, value)
            is JsonObject -> (value["data"] as? JsonArray)?.let { StoredConnectors(value, it) }
            else -> null
        }
    }
}

/**
 * One change of the list. It is applied again whenever the host kept another writer's list, so it
 * must come to the same list when it runs twice. Null means the connector it is about is gone.
 */
internal typealias ConnectorChange = (List<JsonElement>) -> List<JsonElement>?

internal object ConnectorChanges {
    fun put(connector: Connector, index: Int = Int.MAX_VALUE): ConnectorChange = { list ->
        if (list.any { idOf(it) == connector.id }) list else list.toMutableList().apply { add(index.coerceIn(0, size), connector.stored()) }
    }

    /** The one entry with [id], made by [entry] from the names the others have: added, or in the place of the one that is there. */
    fun set(id: String, entry: (taken: Set<String>) -> Connector?): ConnectorChange = { list ->
        val at = list.indexOfFirst { idOf(it) == id }
        val taken = list.filterIndexed { index, _ -> index != at }.mapNotNull(Connector::parse).mapTo(HashSet()) { it.name }
        entry(taken)?.stored()?.let { made -> if (at < 0) list + made else list.toMutableList().apply { this[at] = made } }
    }

    fun remove(id: String): ConnectorChange = { list -> list.filterNot { idOf(it) == id } }

    fun edit(id: String, change: (Connector) -> Connector): ConnectorChange = { list ->
        val index = list.indexOfFirst { idOf(it) == id }
        val connector = list.getOrNull(index)?.let(Connector::parse)
        connector?.let { list.toMutableList().apply { this[index] = change(it).stored() } }
    }

    fun idOf(entry: JsonElement): String? = ((entry as? JsonObject)?.get("id") as? JsonPrimitive)?.takeIf { it.isString }?.content
}
