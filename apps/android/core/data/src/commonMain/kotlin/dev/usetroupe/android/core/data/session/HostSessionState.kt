package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.RefusalReason

/**
 * Where one host's session stands, as the UI shows it. Only [NeedsPairing] and [Refused] ask
 * the user to act; every transient problem is [Connecting] or [Reconnecting] and heals by
 * itself (the PWA's "press Reconnect" never applies here).
 */
sealed interface HostStatus {
    /** True only when nothing changes until the user acts: re-pair, or fix the host. */
    val needsUserAction: Boolean get() = false

    /** Not started, or stopped. */
    data object Offline : HostStatus

    /** The first connect since start: racing routes, opening, authenticating. */
    data object Connecting : HostStatus

    /**
     * Retrying on its own: the socket dropped, the host is unreachable on every route, or the
     * network changed. [attempt] counts failed attempts since the last connect; [reason] is the
     * last drop, if there was one.
     */
    data class Reconnecting(val attempt: Int, val reason: DisconnectReason?) : HostStatus

    /** Authenticated, priority chats resubscribed. */
    data class Connected(val session: AuthenticatedSession) : HostStatus

    /** Signed in but waiting for the host owner; show [approvalCode] when present. */
    data class PendingApproval(val approvalCode: String?) : HostStatus {
        override fun toString(): String = "PendingApproval(approvalCode=${approvalCode?.let { "<set>" }})"
    }

    /** The host no longer trusts this device (revoked, rejected, unknown credential): pair again. */
    data class NeedsPairing(val reason: RefusalReason) : HostStatus {
        override val needsUserAction: Boolean get() = true
    }

    /** Terminal for another reason: remote access off, host key changed, protocol mismatch, no route. */
    data class Refused(val reason: RefusalReason) : HostStatus {
        override val needsUserAction: Boolean get() = true
    }
}

/**
 * One host in [HostSessionManager.states]. [route] is the route the session socket uses (or is
 * about to use); [write] mirrors `capabilities.write`, false while not connected, so mutating
 * actions hide; [approvalCode] is set while [HostStatus.PendingApproval]; [plainRoutesOff] are
 * the host's plain `http://` LAN and tailnet routes that "Allow plain LAN connections" being
 * off keeps this phone from trying.
 */
data class HostSessionState(
    val hostId: String,
    val status: HostStatus,
    val route: StoredRoute?,
    val write: Boolean,
    val approvalCode: String?,
    val plainRoutesOff: List<StoredRoute> = emptyList(),
) {
    override fun toString(): String =
        "HostSessionState(hostId=$hostId, status=$status, route=${route?.url}, write=$write, " +
            "approvalCode=${approvalCode?.let { "<set>" }}, plainRoutesOff=${plainRoutesOff.map { it.url }})"
}
