package dev.usetroupe.android.bench

import dev.usetroupe.android.AppGraph
import dev.usetroupe.android.connect.SignInPort
import dev.usetroupe.android.connect.SignInState
import dev.usetroupe.android.core.data.domain.HostDomain
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.session.ConnectionSettings
import dev.usetroupe.android.core.data.session.InMemoryConnectionSettings
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import dev.usetroupe.android.hosts.Account
import dev.usetroupe.android.hosts.FleetSnapshot
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.hosts.OpenHostResult
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.session.DomainWorkspace
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import dev.usetroupe.android.ui.HandoffMapping
import dev.usetroupe.android.ui.ShownLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch

/**
 * The app graph of the benchmark build types: one saved host, connected, whose workspace is the
 * shipped [DomainWorkspace] over a [HostDomain] over [BenchHostLink]. Everything from the domain
 * repositories up is production code; there is no socket, no Keystore and no Room cache (a
 * cache persists across the process kills between iterations, so iteration 1 would differ).
 *
 * Cold start lands on the launcher of the benchmark project; the journeys open chats from the
 * drawer like a user does.
 */
internal class BenchGraph : AppGraph {
    /** Main-thread scope, as in `AppContainer`: the transcript repository is dispatcher-confined. */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val link = BenchHostLink()
    private val workspace = DomainWorkspace(
        hostId = BenchFixture.HOST_ID,
        domain = HostDomain(link, scope, BenchFixture.HOST_ID, handoff = HandoffMapping),
        link = link,
    )

    override val hosts: HostsPort = BenchHosts()
    override val sessions: SessionPort = BenchSessions(workspace)
    override val signIn: SignInPort = BenchSignIn()
    override val signInUrls: Flow<String> = emptyFlow()
    override val settings: ConnectionSettings = InMemoryConnectionSettings()
    override val appState: LastPlaceStore =
        InMemoryLastPlaceStore(LastPlace(hostId = BenchFixture.HOST_ID, projectId = BenchFixture.PROJECT_ID))

    init {
        scope.launch { workspace.refresh() }
    }
}

private class BenchSessions(workspace: HostWorkspace) : SessionPort {
    override val links: StateFlow<Map<String, LinkState>> =
        MutableStateFlow<Map<String, LinkState>>(mapOf(BenchFixture.HOST_ID to LinkState.Connected(write = true)))
    override val activeHostId: StateFlow<String?> = MutableStateFlow<String?>(BenchFixture.HOST_ID)
    override val shownLink: Flow<ShownLink> = flowOf(ShownLink(LinkState.Connected(write = true)))
    override val workspace: StateFlow<HostWorkspace?> = MutableStateFlow<HostWorkspace?>(workspace)

    override fun setVisibleChats(hostId: String, chatIds: List<SessionId>) = Unit

    override val deviceChanges: StateFlow<Map<String, DeviceChangesBannerUi>> =
        MutableStateFlow<Map<String, DeviceChangesBannerUi>>(emptyMap())

    override fun askToMakeChanges(hostId: String) = Unit

    override fun acknowledgeChangesApproved(hostId: String) = Unit
}

private class BenchHosts : HostsPort {
    override val hosts: StateFlow<List<SavedHost>?> = MutableStateFlow<List<SavedHost>?>(
        listOf(
            SavedHost(
                hostId = BenchFixture.HOST_ID,
                name = BenchFixture.HOST_NAME,
                pinnedPublicSpki = "bench-spki",
                fingerprint = "bench-fingerprint",
                e2eeOnly = false,
                routes = listOf(StoredRoute("https://bench.invalid", ConnectRouteKind.CUSTOM)),
                lastRouteByNetwork = emptyMap(),
                addedAt = BenchFixture.NOW - 86_400_000,
                lastSeenAt = BenchFixture.NOW,
                archived = false,
            ),
        ),
    )
    override val fleet: StateFlow<FleetSnapshot> = MutableStateFlow(FleetSnapshot())
    override val account: StateFlow<Account> = MutableStateFlow(Account(signedIn = false))

    override suspend fun refreshFleet() = Unit

    override suspend fun open(hostId: String): OpenHostResult = OpenHostResult.Started

    override suspend fun pair(link: AddHostInput.PairingLink): OpenHostResult = UNAVAILABLE

    override suspend fun pairWithCode(address: String, code: String): OpenHostResult = UNAVAILABLE

    override suspend fun openAddress(url: String): OpenHostResult = UNAVAILABLE

    override suspend fun rename(hostId: String, name: String): Boolean = false

    override suspend fun setArchived(hostId: String, archived: Boolean): Boolean = false

    override suspend fun remove(hostId: String): Boolean = false

    override suspend fun signOut() = Unit

    private companion object {
        val UNAVAILABLE = OpenHostResult.Failed("The benchmark build has one fixed host.")
    }
}

private class BenchSignIn : SignInPort {
    override val state: StateFlow<SignInState> = MutableStateFlow<SignInState>(SignInState.Idle)

    override fun start() = Unit

    override fun reopenBrowser() = Unit

    override fun pollNow() = Unit

    override fun cancel() = Unit

    override fun reset() = Unit
}
