package dev.usetroupe.android.ui

import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort

/** "Copy connection log", from the computer picker or from Preferences. */
object ConnectionReport {
    /** How many log lines the report takes. */
    const val LOG_LINES = 200

    /**
     * The connection steps of [hostId], the shown host, for a bug report: which computer, how it stands, the
     * routes it has, then the newest [LOG_LINES] log lines. Nothing secret is in any of them.
     */
    fun build(
        hosts: HostsPort,
        sessions: SessionPort,
        hostId: String? = sessions.activeHostId.value,
        connectionLog: (hostId: String?) -> List<String> = { ConnectionLog.lines(it, LOG_LINES) },
    ): String {
        val host = hosts.hosts.value?.firstOrNull { it.hostId == hostId }
        val link = hostId?.let { sessions.links.value[it] }
        val header = buildList {
            add("Troupe connection log")
            add("Computer: ${host?.name ?: "none"} (${hostId ?: "no computer shown"})")
            add("State: ${describe(link)}")
            host?.routes?.forEach { add("Route: ${it.kind.wire} ${it.url}") }
            add("Fleet online: ${hostId?.let { hosts.fleet.value.online[it] } ?: "unknown"}")
        }
        val lines = connectionLog(hostId).ifEmpty { listOf("(no connection steps logged yet)") }
        return ConnectionLog.redact((header + "" + lines).joinToString("\n"))
    }

    private fun describe(link: LinkState?): String = when (link) {
        null -> "not started"
        is LinkState.Reconnecting -> "reconnecting, attempt ${link.attempt}${link.detail?.let { ": $it" }.orEmpty()}" +
            link.plainRoutesOff.takeIf { it.isNotEmpty() }?.let { "; plain http off, skipping ${it.joinToString()}" }.orEmpty()
        is LinkState.Refused -> "refused: ${link.message}"
        LinkState.Offline -> "offline"
        LinkState.Connecting -> "connecting"
        is LinkState.Connected -> "connected, write=${link.write}"
        is LinkState.Pending -> "waiting for approval"
        is LinkState.NeedsPairing -> if (link.rejected) "rejected by the owner" else "needs pairing"
        LinkState.PolicyOff -> "remote access is off"
    }
}
