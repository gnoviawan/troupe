package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.ws.ConnectionText
import dev.usetroupe.android.core.net.ws.RefusalReason
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.runningFold

/**
 * Where the shown host's connection stands, in the words the screens need. It is a pure
 * projection of [HostSessionState] so the ViewModels and their tests never build a socket.
 *
 * Only [NeedsPairing], [PolicyOff] and [Refused] ask the user to act. Every other state heals
 * by itself: there is no Reconnect button for a transient drop (W1 `HostStatus`).
 */
sealed interface LinkState {
    /** Not started yet, or stopped. */
    data object Offline : LinkState

    /** The first connect since start. */
    data object Connecting : LinkState

    /**
     * Retrying on its own after a drop; shown quietly. [detail] is why the last attempt failed
     * and on which route ("Relay refused (503 computer offline)"), for the host row's status line.
     * [plainRoutesOff] names the kinds of plain http route ("Tailnet", "LAN") this phone skips
     * because Allow plain LAN connections is off. [write] is what the computer allowed this phone
     * before the drop; null when it never said.
     */
    data class Reconnecting(
        val attempt: Int,
        val detail: String? = null,
        val plainRoutesOff: List<String> = emptyList(),
        val write: Boolean? = null,
    ) : LinkState

    /** Signed in. [write] is the host's `capabilities.write`; [deviceId] is this phone in the host's devices. */
    data class Connected(val write: Boolean, val deviceId: String? = null) : LinkState

    /** Waiting for the host owner to approve this device. */
    data class Pending(val approvalCode: String?) : LinkState

    /** The host no longer trusts this device: pair again. [rejected] is a refusal by the owner. */
    data class NeedsPairing(val rejected: Boolean) : LinkState

    /** `REMOTE_POLICY_OFF`: remote access is turned off on the host. */
    data object PolicyOff : LinkState

    /** Terminal for another reason (host key changed, protocol mismatch, no usable route). */
    data class Refused(val message: String) : LinkState

    val needsUserAction: Boolean
        get() = this is NeedsPairing || this is PolicyOff || this is Refused

    /** Whether this phone may make changes, as the computer last said it. Null while it has not. */
    val mayWrite: Boolean?
        get() = when (this) {
            is Connected -> write
            is Reconnecting -> write
            else -> null
        }

    companion object {
        /** The link of every host. A drop keeps what the computer allowed this phone. */
        fun follow(states: Flow<Map<String, HostSessionState>>): Flow<Map<String, LinkState>> =
            states.runningFold(emptyMap()) { before, now ->
                now.mapValues { (hostId, state) ->
                    val link = of(state)
                    if (link is Reconnecting) link.copy(write = before[hostId]?.mayWrite) else link
                }
            }

        fun of(state: HostSessionState?): LinkState = when (val status = state?.status) {
            null, HostStatus.Offline -> Offline
            HostStatus.Connecting -> Connecting
            is HostStatus.Reconnecting -> Reconnecting(
                attempt = status.attempt,
                detail = status.reason?.let { ConnectionText.reason(it, via = state.route?.let(::routeName)) },
                plainRoutesOff = state.plainRoutesOff.map(::routeName).distinct(),
            )
            is HostStatus.Connected -> Connected(state.write, status.session.device.id.value)
            is HostStatus.PendingApproval -> Pending(status.approvalCode ?: state.approvalCode)
            is HostStatus.NeedsPairing -> NeedsPairing(rejected = status.reason is RefusalReason.Rejected)
            is HostStatus.Refused -> refused(status.reason)
        }

        /** The route kind as the status line names it. */
        fun routeName(route: StoredRoute): String = when (route.kind) {
            ConnectRouteKind.LAN -> "LAN"
            ConnectRouteKind.TAILNET -> "Tailnet"
            ConnectRouteKind.TUNNEL, ConnectRouteKind.CLOUDFLARED -> "Tunnel"
            ConnectRouteKind.RELAY, ConnectRouteKind.CONNECT_RELAY -> "Relay"
            ConnectRouteKind.CUSTOM -> "Custom address"
            ConnectRouteKind.UNKNOWN -> "Route"
        }

        private fun refused(reason: RefusalReason): LinkState = when (reason) {
            RefusalReason.RemotePolicyOff -> PolicyOff
            RefusalReason.NoCredential -> NeedsPairing(rejected = false)
            is RefusalReason.Rejected -> NeedsPairing(rejected = true)
            is RefusalReason.Revoked, is RefusalReason.RePair -> NeedsPairing(rejected = false)
            RefusalReason.HostKeyChanged ->
                Refused("This computer's key changed. Remove it and pair again if you trust it.")
            is RefusalReason.HostIdMismatch -> Refused("This address answered as a different computer.")
            is RefusalReason.ProtocolMismatch -> Refused("This computer runs a Troupe version this app cannot talk to.")
            RefusalReason.InsecureRoute ->
                Refused("This computer is only reachable over plain http. Turn on Allow plain LAN connections in Settings, under Computers, to use it.")
            is RefusalReason.InvalidRoute -> Refused("This computer has no address this phone can reach.")
            is RefusalReason.Unauthorized -> Refused(reason.message.ifBlank { "This computer refused the sign-in." })
        }
    }
}
