package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.net.ws.ConnectionState
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.HostCredential
import dev.usetroupe.android.core.net.ws.HostCredentialStore
import dev.usetroupe.android.core.net.ws.HostPin
import dev.usetroupe.android.core.net.ws.HostRoute
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionSubscription
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.model.SessionEvent
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first

/** The saved-host reads and writes the session manager needs. */
interface HostDirectory {
    suspend fun host(hostId: String): SavedHost?

    suspend fun recordLastGoodRoute(hostId: String, networkKey: String, routeUrl: String)
}

/** [HostDirectory] over the saved hosts in Room. */
fun HostRepository.asHostDirectory(): HostDirectory = object : HostDirectory {
    override suspend fun host(hostId: String): SavedHost? = findHost(hostId)

    override suspend fun recordLastGoodRoute(hostId: String, networkKey: String, routeUrl: String) =
        this@asHostDirectory.recordLastGoodRoute(hostId, networkKey, routeUrl)
}

/**
 * Builds a [HostConnection] for one host and route. The manager passes the trust store and
 * enrollment source (probes get a store that never clears trust and no enrollment secret);
 * the factory supplies the device identity, sockets, timing and dispatcher.
 */
fun interface HostConnectionFactory {
    suspend fun create(
        pin: HostPin,
        route: HostRoute,
        credentials: HostCredentialStore,
        enrollment: EnrollmentSource,
    ): HostConnection
}

/**
 * A chat subscription whose cursor the manager persists (protocol.md §4.6): written at most
 * once per interval while events stream, on background, and on [close].
 */
class ChatSubscription internal constructor(
    val hostId: String,
    private val subscription: SessionSubscription,
    private val onClose: () -> Unit,
) {
    val sessionId: SessionId get() = subscription.sessionId

    /** Single collector; see [SessionSubscription.updates]. */
    val updates: Flow<SessionUpdate> get() = subscription.updates

    val pendingPermissions: StateFlow<List<SessionEvent.PermissionRequested>> get() = subscription.pendingPermissions

    val cursor: StateFlow<SessionCursor> get() = subscription.cursor

    fun close() = onClose()
}

/**
 * The store a route probe signs in with: the real credential, but a refusal on a probe never
 * clears trust. The session socket, started on the refusing route, does that itself, so there
 * is one path that clears trust.
 */
internal class ProbeCredentials(private val delegate: HostCredentialStore) : HostCredentialStore {
    override suspend fun credential(hostId: String): HostCredential? = delegate.credential(hostId)

    override suspend fun saveCredential(hostId: String, credential: HostCredential) =
        delegate.saveCredential(hostId, credential)

    override suspend fun clearTrust(hostId: String, reason: RefusalReason) = Unit
}

/**
 * A probe is a full `/ws` sign-in on one route (connect-relay §3.2 step 4): E2EE pinned to the
 * host key on a relay, `authChallenge` naming the pinned host, signed `authenticate`, and a
 * reply whose `host.id` and `host.publicSpki` match the pin (all enforced by [HostConnection]).
 * Approved or pending both prove the host. A device with no credential sends no secret on a
 * probe: the challenge alone proves the route ([ProbeOutcome.Answered]). Any other refusal or a
 * drop is the route's failure. The connection is closed on any failure and on cancellation.
 */
internal class ConnectionProbe(
    private val factory: HostConnectionFactory,
    private val pin: HostPin,
    private val credentials: HostCredentialStore,
    private val hostRoute: (StoredRoute) -> HostRoute,
) : RouteProbe<HostConnection> {
    override suspend fun probe(route: StoredRoute): ProbeOutcome<HostConnection> {
        val connection = factory.create(pin, hostRoute(route), ProbeCredentials(credentials), EnrollmentSource.None)
        var keep = false
        try {
            connection.start()
            val state = connection.state.first {
                it is ConnectionState.Connected || it is ConnectionState.PendingApproval ||
                    it is ConnectionState.Refused || it is ConnectionState.Reconnecting
            }
            return when (state) {
                is ConnectionState.Connected -> {
                    keep = true
                    ProbeOutcome.Authenticated(state.session.host.id, state.session.host.publicSpki, connection)
                }
                is ConnectionState.PendingApproval -> {
                    keep = true
                    ProbeOutcome.Authenticated(pin.hostId, pin.hostPublicSpki, connection, pending = true)
                }
                is ConnectionState.Refused -> when (val reason = state.reason) {
                    // The socket checks the challenge names the pinned host before it looks for a
                    // credential (`DeviceSignIn.prepare`), so this refusal proves the route.
                    RefusalReason.NoCredential -> ProbeOutcome.Answered(pin.hostId)
                    is RefusalReason.HostIdMismatch -> ProbeOutcome.Failed(RouteFailure.Reason.WrongHost(reason.actual))
                    else -> ProbeOutcome.Failed(RouteFailure.Reason.Refused(reason))
                }
                is ConnectionState.Reconnecting -> ProbeOutcome.Failed(RouteFailure.Reason.Dropped(state.reason))
                else -> error("unreachable probe state $state")
            }
        } finally {
            if (!keep) connection.close()
        }
    }
}
