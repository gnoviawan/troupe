package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.domain.AgentsRepository
import dev.usetroupe.android.core.data.domain.ChatActions
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.PickerRepository
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** Everything about the connectors of one computer, for the composer's sheet and for Settings. */
class HostConnectors(
    private val link: HostLink,
    private val scope: CoroutineScope,
    /** The list: read, switch, add, edit, remove, put back. */
    val list: ConnectorsRepository,
    agents: AgentsRepository,
    picker: PickerRepository,
    actions: ChatActions,
    onInstallGone: (requestId: String) -> Unit,
) {
    /** What open chats run with, and restarts. */
    val chats: ChatConnectors = ChatConnectors(link, list, agents, picker, actions, scope)

    /** Search the registry. */
    val catalog: ConnectorCatalog = ConnectorCatalog(link)

    /** Status, tools, icons and sign-in. */
    val services: ConnectorServices = ConnectorServices(WorkspaceHttp { link.request(WsMethods.HttpInvoke, it) })

    /** Whether the connectors work, and their logos: one answer for every screen that shows them. */
    val health: ConnectorHealth = ConnectorHealth(services, catalog, scope)

    /** What the agents that run now can do, by their config. The others did not say it to this phone. */
    val capabilities: Flow<Map<String, AgentCapabilities>> =
        agents.agents.map { running -> running.mapNotNull { agent -> agent.configId?.let { it to agent.capabilities } }.toMap() }.distinctUntilChanged()

    /** Answers to the install requests of agents. */
    val requests: AgentInstalls = AgentInstalls(link, onInstallGone)

    /** A new install from the catalog; one for each time the reader opens it. */
    fun install(): ConnectorInstall = ConnectorInstall(link, list, scope)
}
