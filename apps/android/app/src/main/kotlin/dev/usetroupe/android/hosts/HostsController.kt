package dev.usetroupe.android.hosts

import dev.usetroupe.android.connect.ConnectGateway
import dev.usetroupe.android.connect.PollOutcome
import dev.usetroupe.android.connect.SignInSink
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.session.ConnectSessionStore
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.data.session.RepositoryHostCredentialStore
import dev.usetroupe.android.core.data.session.StoredConnectSession
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.net.connect.ConnectError
import dev.usetroupe.android.core.net.connect.ConnectResult
import dev.usetroupe.android.core.net.connect.ConnectRoute
import dev.usetroupe.android.core.net.connect.HttpOutcome
import dev.usetroupe.android.core.net.connect.HttpRequest
import dev.usetroupe.android.core.net.connect.HttpTransport
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.SocketFactory
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import dev.usetroupe.android.platform.ioDispatcher
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import dev.usetroupe.android.session.PendingEnrollments

/**
 * [HostsPort] over Room, the Connect session store, the Connect client and the session manager.
 *
 * Enrollment paths (connect-relay §5.2):
 * - **Fleet host, signed in:** `POST /v1/grants` with the host's own device key as DPoP, then
 *   race its routes with the grant as the one-time secret.
 * - **Pairing link:** save the host pinned to the link's key, offer the code, open only the
 *   link's route (the manager never races a one-time secret). A direct link to a host this
 *   device has never pinned reads the key from the host's `authChallenge` and checks it against
 *   the link's fingerprint first ([HostKeyProbe]).
 * - **Address:** `GET {url}/health` names the host; a fleet host then takes the grant path.
 *
 * Each secret lives in [PendingEnrollments] until the host answers.
 */
class HostsController(
    private val repository: HostRepository,
    private val credentials: RepositoryHostCredentialStore,
    private val sessions: ConnectSessionStore,
    private val gateway: ConnectGateway,
    private val enrollments: PendingEnrollments,
    private val manager: HostSessionManager,
    private val hostKeys: HostKeyManager,
    private val http: HttpTransport,
    sockets: SocketFactory,
    private val scope: CoroutineScope,
    private val clock: () -> Long = ::epochMillis,
    private val keyProbe: HostKeyProbe = HostKeyProbe(sockets),
    /** Ends what this phone keeps on a computer (push messages) while the connection still stands. */
    private val beforeRemove: suspend (hostId: String) -> Unit = {},
    /** The same for every computer, while the account still opens the way to them. */
    private val beforeSignOut: suspend () -> Unit = {},
) : HostsPort, SignInSink {
    override val hosts: StateFlow<List<SavedHost>?> =
        repository.observeHosts().stateIn(scope, SharingStarted.Eagerly, null)

    /**
     * Held while a pairing saves a computer and starts it. Saving wakes the app's start, which
     * opens the first saved computer: that has to find the pairing under way, not a second one to begin.
     */
    private val pairing = Mutex()

    private val _fleet = MutableStateFlow(FleetSnapshot())
    override val fleet: StateFlow<FleetSnapshot> = _fleet.asStateFlow()

    override val account: StateFlow<Account> = sessions.session
        .map { session -> Account(signedIn = session != null && !session.isExpiredAt(clock()), login = session?.user?.githubLogin) }
        .stateIn(scope, SharingStarted.Eagerly, Account(signedIn = false))

    init {
        // The answer to a one-time secret spends it; a host that names itself replaces a placeholder name.
        // Only a new status is an answer: the others come along with every change of any computer, and one
        // that is paired again still has its old refusal until it stops.
        scope.launch {
            var before = emptyMap<String, HostStatus>()
            manager.states.collect { states ->
                val now = states.mapValues { it.value.status }
                val changed = now.filter { (hostId, status) -> before[hostId] != status }
                before = now
                for ((hostId, status) in changed) {
                    when (status) {
                        is HostStatus.Connected -> {
                            enrollments.clear(hostId)
                            adoptHostName(hostId, status.session.host.displayName)
                        }
                        is HostStatus.PendingApproval, is HostStatus.NeedsPairing -> enrollments.clear(hostId)
                        // A skipped plain http route sent nothing: the code stays for when the user allows it.
                        is HostStatus.Refused -> if (status.reason != RefusalReason.InsecureRoute) enrollments.clear(hostId)
                        else -> Unit
                    }
                }
            }
        }
        scope.launch { refreshFleet() }
    }

    override suspend fun signedIn(outcome: PollOutcome.Authenticated, connectUrl: String) {
        sessions.save(
            StoredConnectSession.of(
                connectUrl = connectUrl,
                sessionToken = outcome.sessionToken,
                issuerPublicSpki = outcome.issuerPublicSpki,
                user = outcome.user,
                entitlement = outcome.entitlement,
                nowMs = clock(),
            ),
        )
        refreshFleet()
    }

    override suspend fun refreshFleet() {
        val session = activeSession() ?: return
        _fleet.value = _fleet.value.copy(loading = true, error = null)
        when (val result = gateway.fleet(session.sessionToken)) {
            is ConnectResult.Success -> {
                runCatching { repository.mergeFleet(result.value.hosts) }
                _fleet.value = FleetSnapshot(online = result.value.hosts.associate { it.hostId to it.online })
            }
            is ConnectResult.Failure -> {
                ConnectionLog.record(null, "fleet failed: ${describe(result.error)}")
                if (result.error is ConnectError.Unauthorized) sessions.clear()
                _fleet.value = _fleet.value.copy(loading = false, error = FLEET_ERROR)
            }
        }
    }

    override suspend fun open(hostId: String): OpenHostResult {
        val saved = pairing.withLock {
            val saved = repository.findHost(hostId) ?: return OpenHostResult.Failed("This computer is no longer saved.")
            val enrolled = credentials.isEnrolled(hostId)
            ConnectionLog.record(
                hostId,
                "open: credential=${if (enrolled) "stored" else "none"} grant=${if (enrollments.has(hostId)) "held" else "none"} " +
                    "routes=${saved.routes.joinToString { "${it.kind.wire} ${it.url}" }.ifEmpty { "none" }}",
            )
            if (enrolled || enrollments.has(hostId)) {
                manager.selectHost(hostId)
                return OpenHostResult.Started
            }
            saved
        }
        when (val grant = grantFor(saved)) {
            is OpenHostResult.Started -> restart(hostId, preferredRouteUrl = null)
            else -> {
                manager.selectHost(hostId)
                return grant
            }
        }
        return OpenHostResult.Started
    }

    override suspend fun pair(link: AddHostInput.PairingLink): OpenHostResult {
        val existing = repository.findHost(link.hostId)
        val probedSpki = if (existing == null && !link.isRelay) {
            val challenge = keyProbe.challenge(link.url) ?: return OpenHostResult.Failed(ERROR_ADDRESS_UNREACHABLE)
            ConnectionLog.record(link.hostId, "pairing link: host key read from ${link.url} (host ${if (challenge.hostId == link.hostId) "matches" else "differs"})")
            challenge.publicSpki.takeIf { challenge.hostId == link.hostId }
        } else {
            null
        }
        return when (val plan = PairingPlan.of(link, existing, probedSpki)) {
            is PairingPlan.Refused -> OpenHostResult.Failed(plan.message)
            is PairingPlan.Enroll -> {
                val route = ConnectRoute(url = plan.routeUrl, kind = plan.routeKind, source = "pairing")
                val keep = existing?.routes.orEmpty()
                    .filterNot { it.url == plan.routeUrl }
                    .map { ConnectRoute(it.url, it.kind, it.source) }
                pairing.withLock {
                    repository.saveHost(
                        hostId = plan.hostId,
                        name = plan.name ?: PLACEHOLDER_NAME,
                        pinnedPublicSpki = plan.spki,
                        e2eeOnly = existing?.e2eeOnly ?: false,
                        routes = keep + route,
                    )
                    enrollments.offerPairingCode(plan.hostId, plan.code)
                    restart(plan.hostId, preferredRouteUrl = plan.routeUrl)
                }
                OpenHostResult.Started
            }
        }
    }

    override suspend fun pairWithCode(address: String, code: String): OpenHostResult {
        val base = address.trim().trimEnd('/')
        val hostId = healthHostId(base) ?: return OpenHostResult.Failed(ERROR_ADDRESS_UNREACHABLE)
        val existing = repository.findHost(hostId)
            ?: return OpenHostResult.Failed(PairingPlan.ERROR_DIRECT_UNKNOWN)
        val fingerprint = existing.fingerprint.ifEmpty { return OpenHostResult.Failed(PairingPlan.ERROR_DIRECT_UNKNOWN) }
        return pair(AddHostInput.PairingLink(url = base, pairingCode = code.trim(), hostId = hostId, keyFingerprint = fingerprint))
    }

    override suspend fun openAddress(url: String): OpenHostResult {
        val hostId = healthHostId(url) ?: return OpenHostResult.Failed(ERROR_ADDRESS_UNREACHABLE)
        repository.findHost(hostId) ?: return OpenHostResult.NeedsPairing(ERROR_ADDRESS_NEEDS_QR)
        return open(hostId)
    }

    override suspend fun rename(hostId: String, name: String): Boolean = guard {
        val saved = repository.findHost(hostId) ?: return@guard false
        repository.saveHost(
            hostId = hostId,
            name = name.trim(),
            pinnedPublicSpki = saved.pinnedPublicSpki,
            e2eeOnly = saved.e2eeOnly,
            routes = saved.routes.map { ConnectRoute(it.url, it.kind, it.source) },
        )
        true
    }

    override suspend fun setArchived(hostId: String, archived: Boolean): Boolean = guard {
        repository.setArchived(hostId, archived)
        true
    }

    override suspend fun remove(hostId: String): Boolean = guard {
        leave(hostId)
        manager.forget(hostId)
        enrollments.clear(hostId)
        repository.removeHost(hostId)
        true
    }

    override suspend fun leave(hostId: String) = courtesy(BEFORE_REMOVE_MS) { beforeRemove(hostId) }

    override suspend fun signOut() {
        courtesy(BEFORE_REMOVE_MS) { beforeSignOut() }
        val session = sessions.load()
        if (session != null) runCatching { gateway.logout(session.sessionToken) }
        sessions.clear()
        _fleet.value = FleetSnapshot()
    }

    private suspend fun grantFor(saved: SavedHost): OpenHostResult {
        val session = activeSession() ?: return OpenHostResult.NeedsPairing(ERROR_NEEDS_PAIRING)
        val signer = withContext(ioDispatcher) { hostKeys.signer(saved.hostId) }
        return when (val result = gateway.createGrant(session.sessionToken, saved.hostId, signer)) {
            is ConnectResult.Success -> {
                ConnectionLog.record(saved.hostId, "Connect grant issued, expires in ${(result.value.expiresAtMs - clock()) / 1000}s")
                enrollments.offerConnectGrant(saved.hostId, result.value.connectGrant, result.value.expiresAtMs)
                OpenHostResult.Started
            }
            is ConnectResult.Failure -> when (result.error.also { ConnectionLog.record(saved.hostId, "Connect grant failed: ${describe(it)}") }) {
                is ConnectError.NotFound, is ConnectError.Forbidden -> OpenHostResult.NeedsPairing(ERROR_NEEDS_PAIRING)
                is ConnectError.Unauthorized -> {
                    sessions.clear()
                    OpenHostResult.NeedsPairing(ERROR_NEEDS_PAIRING)
                }
                else -> OpenHostResult.Failed(FLEET_ERROR)
            }
        }
    }

    /** A Connect failure for the log: its kind and message, which never carry a token or grant. */
    private fun describe(error: ConnectError): String = when (error) {
        is ConnectError.Unauthorized -> "401 ${error.code}"
        is ConnectError.Forbidden -> "403 ${error.code}"
        is ConnectError.NotFound -> "404 ${error.code}"
        is ConnectError.RateLimited -> "429 retry after ${error.retryAfterSeconds ?: "?"}s"
        is ConnectError.Refused -> "${error.status} ${error.code}"
        is ConnectError.ServerError -> "${error.status}"
        is ConnectError.Network -> "network: ${error.cause?.let { it::class.simpleName } ?: "error"} ${error.cause?.message.orEmpty()}"
        is ConnectError.Protocol -> "protocol: ${error.message}"
    }

    /** A host that was refused for want of a secret is stopped and started again with the new one. */
    private fun restart(hostId: String, preferredRouteUrl: String?) {
        manager.stop(hostId)
        manager.start(hostId, preferredRouteUrl)
        manager.selectHost(hostId)
    }

    private suspend fun adoptHostName(hostId: String, displayName: String) {
        if (displayName.isBlank()) return
        val saved = repository.findHost(hostId) ?: return
        if (saved.name != PLACEHOLDER_NAME) return
        rename(hostId, displayName)
    }

    private suspend fun activeSession(): StoredConnectSession? =
        sessions.load()?.takeUnless { it.isExpiredAt(clock()) }

    /** `GET {url}/health` → `hostId` (`host_routes.rs:39-80`); it carries no host key. */
    private suspend fun healthHostId(url: String): String? {
        val answer = try {
            http.execute(HttpRequest("GET", url.trimEnd('/') + "/health", headers = emptyMap(), body = null))
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            return null
        }
        if (answer !is HttpOutcome.Reply || answer.status !in 200..299) return null
        return runCatching { Json.parseToJsonElement(answer.body).jsonObject["hostId"]?.jsonPrimitive?.content }.getOrNull()
    }

    private suspend fun guard(block: suspend () -> Boolean): Boolean = try {
        block()
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        false
    }

    companion object {
        /** Until the host names itself in its `authenticate` reply. */
        const val PLACEHOLDER_NAME = "Troupe computer"
        private const val BEFORE_REMOVE_MS = 3_000L
        const val FLEET_ERROR = "Could not reach Troupe Connect. Try again."
        const val ERROR_NEEDS_PAIRING = "Pair this phone with a QR code from the computer, or sign in with GitHub."
        const val ERROR_ADDRESS_UNREACHABLE = "Could not reach the server. Try again."
        const val ERROR_ADDRESS_NEEDS_QR = "Open Remote access on the computer and scan its pairing QR code."
    }
}
