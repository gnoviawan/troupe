package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorTransport
import kotlinx.serialization.json.JsonElement

/** A connector that is on and was left out, because the agent cannot reach its [transport]. */
data class SkippedConnector(val id: String, val name: String, val transport: ConnectorTransport)

/**
 * The connectors one chat starts with. [skipped] are for a sentence on the screen, and
 * [listUnread] means the chat has none because the list could not be read.
 */
data class LaunchConnectors(
    /** What `create_session` and a reopen carry. Holds secrets. */
    internal val servers: List<JsonElement> = emptyList(),
    val ids: List<String> = emptyList(),
    val skipped: List<SkippedConnector> = emptyList(),
    val listUnread: Boolean = false,
) {
    override fun toString(): String = "LaunchConnectors(ids=$ids, skipped=$skipped, listUnread=$listUnread)"

    companion object {
        val None: LaunchConnectors = LaunchConnectors()
        val Unread: LaunchConnectors = LaunchConnectors(listUnread = true)
    }
}

/** Whether an agent with these capabilities can use [connector]. One whose capabilities are not known gets them all. */
fun AgentCapabilities?.reaches(connector: Connector): Boolean = this == null || when (connector.transport) {
    ConnectorTransport.Stdio -> true
    ConnectorTransport.Http -> mcpCapabilities?.http == true
    ConnectorTransport.Sse -> mcpCapabilities?.sse == true
}

/**
 * The connectors of [list] that are on and that the agent can use. One it cannot reach must stay
 * out: the host refuses the whole start for it (`src-tauri/src/acp/manager/gates.rs`). As on the
 * web (`selectMcpServersForAgent`).
 */
internal fun selectConnectors(list: List<Connector>, capabilities: AgentCapabilities?): LaunchConnectors {
    val (sent, skipped) = list.filter { it.enabled }.partition(capabilities::reaches)
    return LaunchConnectors(
        servers = sent.map { it.wire() },
        ids = sent.map { it.id },
        skipped = skipped.map { SkippedConnector(it.id, it.name, it.transport) },
    )
}
