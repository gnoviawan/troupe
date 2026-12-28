package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorsState
import dev.usetroupe.android.core.data.connectors.reaches
import dev.usetroupe.android.core.data.connectors.shortAddress
import dev.usetroupe.android.core.data.connectors.shownLines
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.feature.settings.connectors.ConnectorAgent
import dev.usetroupe.android.feature.settings.connectors.SettingsConnector
import dev.usetroupe.android.feature.settings.connectors.SignInStep
import dev.usetroupe.android.feature.settings.connectors.WorksWith
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOf

/** The connectors of a computer as Settings shows them. */
internal object ConnectorsMapping {
    /** "3 on", or how many need somebody, as far as they were tried. */
    val settingsRow: ComputerRowSource = { ws ->
        val connectors = ws.connectors
        if (connectors == null) {
            flowOf(null)
        } else {
            combine(connectors.list.state, connectors.health.statuses, ::row).distinctUntilChanged()
        }
    }

    fun row(state: ConnectorsState, statuses: Map<String, ConnectorStatus>): SettingsRow {
        val all = (state as? ConnectorsState.Ready)?.connectors ?: return SettingsRow()
        val on = all.filter { it.enabled }
        val waiting = on.count { statuses[it.id] == ConnectorStatus.SignInNeeded || statuses[it.id] == ConnectorStatus.Unreachable }
        return when {
            waiting > 0 -> SettingsRow(if (waiting == 1) "1 needs you" else "$waiting need you", needsYou = true)
            all.isEmpty() -> SettingsRow("None")
            on.isEmpty() -> SettingsRow("All off")
            else -> SettingsRow("${on.size} on")
        }
    }

    fun connector(connector: Connector, status: ConnectorStatus?, logo: String?, signIn: SignInStep, works: WorksWith) = SettingsConnector(
        id = connector.id,
        name = connector.name,
        address = connector.launch.shortAddress(),
        on = connector.enabled,
        logo = logo,
        status = status.takeIf { connector.enabled },
        signIn = signIn,
        works = works,
        command = (connector.launch as? ConnectorLaunch.Command)?.shownLines().orEmpty(),
    )

    /**
     * Every agent can run a command. Whether it can call a server it says when it starts, so only
     * the agents that did are named, by their config in [known].
     */
    fun worksWith(connector: Connector, agents: List<ComposerAgentEntry>, known: Map<String, AgentCapabilities>): WorksWith {
        fun ComposerAgentEntry.shown() = ConnectorAgent(name, ChatMapping.logo(this))
        val here = agents.filter { it.ready }
        if (connector.launch is ConnectorLaunch.Command) return WorksWith(here.map { it.shown() }, not = emptyList(), everyone = true)
        val (can, cannot) = here.filter { it.configId in known }.partition { known[it.configId].reaches(connector) }
        return WorksWith(can.map { it.shown() }, cannot.map { it.name })
    }
}
