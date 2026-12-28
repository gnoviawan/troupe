package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put

// Connectors: the MCP servers every device of a host shares, and what a chat runs with
// (`src/renderer/lib/acp-mcp-persistence.ts` `StoredMcpServer`, `src-tauri/src/acp/config.rs`
// `McpServerConfig`, `src-tauri/src/web/ws/chat_mcp.rs`).
//
// Commands, arguments, addresses, environment and header values can hold a secret. No `toString`
// in this file shows one, so a log line or a crash report cannot either.

/** The store key of the connector list (`src/renderer/lib/acp-mcp-persistence.ts`). */
const val CONNECTORS_STORE_KEY: String = "shared/lww/acp/mcp-servers"

/** How a connector is reached. [wire] is its `type`; an entry without one is [Stdio]. */
enum class ConnectorTransport(val wire: String) {
    Stdio("stdio"),
    Http("http"),
    Sse("sse"),
}

/** One environment variable or header. Only the name is ever printed. */
data class ConnectorValue(val name: String, val value: String) {
    override fun toString(): String = "ConnectorValue($name)"
}

/** What a connector starts or calls. */
sealed interface ConnectorLaunch {
    val transport: ConnectorTransport

    /** A program the computer runs. */
    data class Command(
        val command: String,
        val args: List<String> = emptyList(),
        val env: List<ConnectorValue> = emptyList(),
    ) : ConnectorLaunch {
        override val transport: ConnectorTransport get() = ConnectorTransport.Stdio

        override fun toString(): String = "Command(args=${args.size}, env=${env.map { it.name }})"
    }

    /** A server at [url]; [sse] is the older of the two ways to talk to one. */
    data class Remote(
        val url: String,
        val headers: List<ConnectorValue> = emptyList(),
        val sse: Boolean = false,
    ) : ConnectorLaunch {
        override val transport: ConnectorTransport get() = if (sse) ConnectorTransport.Sse else ConnectorTransport.Http

        override fun toString(): String = "Remote(${transport.wire}, headers=${headers.map { it.name }})"
    }
}

/** Where a connector was installed from (`mcp-install.types.ts` `McpEntryCatalogProvenance`). */
data class ConnectorOrigin(val name: String, val version: String)

/**
 * One entry of the connector list. It keeps the JSON it was read from, so a change writes every
 * field this app does not know back as it was. [parse] is the only way in: an entry it refuses is
 * not a connector, and the list keeps it untouched.
 */
class Connector private constructor(
    private val raw: JsonObject,
    val id: String,
    val name: String,
    val enabled: Boolean,
    val launch: ConnectorLaunch,
    /** Set when it came from the catalog. */
    val origin: ConnectorOrigin?,
) {
    val transport: ConnectorTransport get() = launch.transport

    /** The entry as the list stores it. Holds secrets. */
    fun stored(): JsonObject = raw

    fun withEnabled(on: Boolean): Connector = checkNotNull(parse(JsonObject(raw + ("enabled" to JsonPrimitive(on)))))

    /**
     * This entry with another [name] and [launch]. Fields of the other transport go; unknown fields
     * stay, also those of a variable or header that is still there. The catalog mark says that
     * somebody reviewed what it starts, so it goes with any change of that; another name or another
     * key keeps it (`McpServerDialog.tsx` `commitEdit`).
     */
    fun edited(name: String, launch: ConnectorLaunch): Connector {
        val dropped = if (launch.startsLike(this.launch)) LAUNCH_FIELDS else LAUNCH_FIELDS + "catalog"
        return checkNotNull(parse(JsonObject((raw - dropped) + ("name" to JsonPrimitive(name)) + launch.fields(raw))))
    }

    /**
     * The server as `create_session`, `load_session` and `resume_session` carry it
     * (`acp-mcp-persistence.ts` `toWireServer`), and as `POST /mcp-servers/probe` reads it. No id
     * and no switch. Holds secrets.
     */
    fun wire(): JsonObject = JsonObject(mapOf("name" to JsonPrimitive(name)) + launch.fields())

    override fun equals(other: Any?): Boolean = other is Connector && other.raw == raw

    override fun hashCode(): Int = raw.hashCode()

    override fun toString(): String = "Connector($id, $name, ${transport.wire}, ${if (enabled) "on" else "off"})"

    companion object {
        private val WEB_ADDRESS = Regex("^https?://[^/\\s]", RegexOption.IGNORE_CASE)
        private val LAUNCH_FIELDS = setOf("type", "command", "args", "env", "url", "headers")

        /** The connector in [element], or null when it is not one this app can start. */
        fun parse(element: JsonElement): Connector? {
            val raw = element as? JsonObject ?: return null
            val id = raw.text("id")?.takeIf { it.isNotBlank() } ?: return null
            val name = raw.text("name")?.takeIf { it.isNotBlank() } ?: return null
            val enabled = when (val field = raw["enabled"]) {
                null, JsonNull -> true
                else -> (field as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull ?: return null
            }
            val type = when (val field = raw["type"]) {
                null, JsonNull -> ConnectorTransport.Stdio.wire
                else -> (field as? JsonPrimitive)?.takeIf { it.isString }?.content
            }
            val launch = when (type) {
                ConnectorTransport.Stdio.wire -> ConnectorLaunch.Command(
                    command = raw.text("command")?.takeIf { it.isNotBlank() } ?: return null,
                    args = raw.texts("args") ?: return null,
                    env = raw.values("env") ?: return null,
                )
                ConnectorTransport.Http.wire, ConnectorTransport.Sse.wire -> ConnectorLaunch.Remote(
                    url = raw.text("url")?.takeIf { WEB_ADDRESS.containsMatchIn(it) } ?: return null,
                    headers = raw.values("headers") ?: return null,
                    sse = type == ConnectorTransport.Sse.wire,
                )
                else -> return null
            }
            val origin = (raw["catalog"] as? JsonObject)?.let { from ->
                ConnectorOrigin(from.text("name") ?: return@let null, from.text("version").orEmpty())
            }
            return Connector(raw, id, name, enabled, launch, origin)
        }

        /** A new entry that is on. [catalog] is the provenance the install answered, when it came from there. */
        fun create(id: String, name: String, launch: ConnectorLaunch, catalog: JsonObject? = null): Connector? = parse(
            buildJsonObject {
                put("id", id)
                put("name", name)
                launch.fields().forEach { (key, value) -> put(key, value) }
                put("enabled", true)
                catalog?.let { put("catalog", it) }
            },
        )
    }
}

/** Whether both start the same server, whatever the values of variables and headers (`acp-mcp-persistence.ts` `sameLaunch`). */
private fun ConnectorLaunch.startsLike(other: ConnectorLaunch): Boolean = withoutValues() == other.withoutValues()

private fun ConnectorLaunch.withoutValues(): ConnectorLaunch {
    fun List<ConnectorValue>.names() = map { it.copy(value = "") }
    return when (this) {
        is ConnectorLaunch.Command -> copy(env = env.names())
        is ConnectorLaunch.Remote -> copy(headers = headers.names())
    }
}

/** The fields of an entry that say what it starts; [stored] is the entry they change, for what this app does not know in it. */
private fun ConnectorLaunch.fields(stored: JsonObject? = null): Map<String, JsonElement> = when (this) {
    is ConnectorLaunch.Command -> mapOf(
        "type" to JsonPrimitive(transport.wire),
        "command" to JsonPrimitive(command),
        "args" to JsonArray(args.map { JsonPrimitive(it) }),
        "env" to env.json(stored?.get("env")),
    )
    is ConnectorLaunch.Remote -> mapOf(
        "type" to JsonPrimitive(transport.wire),
        "url" to JsonPrimitive(url),
        "headers" to headers.json(stored?.get("headers")),
    )
}

private fun List<ConnectorValue>.json(stored: JsonElement?): JsonArray {
    val known = (stored as? JsonArray).orEmpty().filterIsInstance<JsonObject>().associateBy { it.text("name") }
    return JsonArray(map { JsonObject(known[it.name].orEmpty() + mapOf("name" to JsonPrimitive(it.name), "value" to JsonPrimitive(it.value))) })
}

private fun JsonObject.text(key: String): String? = (get(key) as? JsonPrimitive)?.takeIf { it.isString }?.contentOrNull

/** The strings at [key]: none when it is absent, null when it holds anything else. */
private fun JsonObject.texts(key: String): List<String>? {
    val field = get(key) ?: return emptyList()
    if (field == JsonNull) return emptyList()
    return (field as? JsonArray)?.map { (it as? JsonPrimitive)?.takeIf(JsonPrimitive::isString)?.content ?: return null }
}

private fun JsonObject.values(key: String): List<ConnectorValue>? {
    val field = get(key) ?: return emptyList()
    if (field == JsonNull) return emptyList()
    return (field as? JsonArray)?.map { entry ->
        val pair = entry as? JsonObject ?: return null
        ConnectorValue(pair.text("name") ?: return null, pair.text("value") ?: return null)
    }
}

/** A payload that may carry a connector's or a login's secrets. One that does is never written to the disk journal. */
interface MayHoldSecrets {
    val holdsSecrets: Boolean
}

/** `get_chat_mcp_servers` reply (`chat_mcp.rs` `view`). */
@Serializable
data class ChatConnectorsReply(
    val sessionId: SessionId,
    /** The ids the chat was last opened with; null when the host cannot name them. */
    val serverIds: List<String>? = null,
    val maxServers: Int? = null,
)
