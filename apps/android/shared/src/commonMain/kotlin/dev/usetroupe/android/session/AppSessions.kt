package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.domain.HostDomain
import dev.usetroupe.android.core.data.domain.HostSnapshots
import dev.usetroupe.android.core.data.domain.ProjectIconStore
import dev.usetroupe.android.core.data.session.SignInAgents
import dev.usetroupe.android.core.data.domain.TranscriptCache
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.data.session.requestChanges
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.ui.HandoffMapping
import dev.usetroupe.android.ui.ShownLink
import dev.usetroupe.android.ui.followLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/** The session manager as the ViewModels see it: link states, the shown host, its workspace. */
interface SessionPort {
    /** One [LinkState] per started host. */
    val links: StateFlow<Map<String, LinkState>>
    val activeHostId: StateFlow<String?>

    /** The link to the shown host and how far its drop has come: one count for every header and the offline page. */
    val shownLink: Flow<ShownLink>

    /** The shown host's repositories, once its connection object exists. */
    val workspace: StateFlow<HostWorkspace?>

    /** The chats on screen, first first: resubscribed before the rest after a reconnect. */
    fun setVisibleChats(hostId: String, chatIds: List<SessionId>)

    /**
     * THIS device's request to make changes, per host, for the view-only card ([DeviceChangesStore]).
     * No entry means there is nothing to show.
     */
    val deviceChanges: StateFlow<Map<String, DeviceChangesBannerUi>>

    /** "Ask to make changes" on [hostId]. Does nothing unless the card offers it, so a double tap sends one request. */
    fun askToMakeChanges(hostId: String)

    /** The "You can make changes" snackbar for [hostId] was shown. */
    fun acknowledgeChangesApproved(hostId: String)
}

/**
 * [SessionPort] over the app's [HostSessionManager]. One [HostDomain] per started host, built
 * the first time the host is shown and kept while the host stays saved, so switching back to a
 * host keeps its open transcripts and queued prompts. Each connect (first or after a drop)
 * re-reads what has no watch: chats, agents and the catalog.
 *
 * [scope] must be single-threaded (the main dispatcher): `TranscriptRepository` is confined
 * to the dispatcher that drives it (W2 deviation 10).
 */
class AppSessions(
    private val manager: HostSessionManager,
    private val cacheFor: (String) -> TranscriptCache?,
    private val snapshots: HostSnapshots,
    private val projectIcons: ProjectIconStore? = null,
    private val signIns: SignInAgents = SignInAgents(),
    private val scope: CoroutineScope,
    clock: () -> Long = ::epochMillis,
) : SessionPort {
    private val workspaces = LinkedHashMap<String, Pair<DomainWorkspace, CoroutineScope>>()

    override val links: StateFlow<Map<String, LinkState>> = LinkState.follow(manager.states)
        .stateIn(scope, SharingStarted.Eagerly, emptyMap())

    override val activeHostId: StateFlow<String?> get() = manager.activeHostId

    override val shownLink: StateFlow<ShownLink> =
        followLink(links, manager.activeHostId, manager.onScreen, clock).stateIn(scope, SharingStarted.Eagerly, ShownLink(link = null))

    private val changes = DeviceChangesStore(manager.states, manager::requestChanges, scope)

    override val deviceChanges: StateFlow<Map<String, DeviceChangesBannerUi>> get() = changes.banners

    override val workspace: StateFlow<HostWorkspace?> =
        combine(manager.activeHostId, manager.states) { hostId, states ->
            hostId?.takeIf { states.containsKey(it) && manager.connection(it) != null }
        }
            .distinctUntilChanged()
            .map { hostId -> hostId?.let(::workspaceFor) }
            .stateIn(scope, SharingStarted.Eagerly, null)

    init {
        scope.launch {
            links
                .map { states -> states.filterValues { it is LinkState.Connected }.keys }
                .distinctUntilChanged()
                .collect { connected ->
                    for (hostId in connected) workspaces[hostId]?.first?.let { scope.launch { it.refresh() } }
                }
        }
        scope.launch {
            manager.states.map { it.keys }.distinctUntilChanged().collect { started ->
                (workspaces.keys - started).forEach(::drop)
            }
        }
    }

    override fun setVisibleChats(hostId: String, chatIds: List<SessionId>) = manager.setVisibleChats(hostId, chatIds)

    override fun askToMakeChanges(hostId: String) = changes.ask(hostId)

    override fun acknowledgeChangesApproved(hostId: String) = changes.acknowledgeApproved(hostId)

    private fun workspaceFor(hostId: String): HostWorkspace {
        workspaces[hostId]?.let { return it.first }
        val child = CoroutineScope(scope.coroutineContext + SupervisorJob(scope.coroutineContext[kotlinx.coroutines.Job]))
        val link = ManagerHostLink(manager, hostId)
        val domain = HostDomain(
            link,
            child,
            hostId,
            cacheFor(hostId),
            handoff = HandoffMapping,
            snapshots = snapshots,
            keptIcons = projectIcons,
            signIns = signIns,
            deviceId = { deviceIdOn(hostId) },
        )
        val workspace = DomainWorkspace(hostId, domain, link)
        workspaces[hostId] = workspace to child
        if (links.value[hostId] is LinkState.Connected) child.launch { workspace.refresh() }
        return workspace
    }

    private fun deviceIdOn(hostId: String): String? =
        (manager.states.value[hostId]?.status as? HostStatus.Connected)?.session?.device?.id?.value

    private fun drop(hostId: String) {
        val (workspace, child) = workspaces.remove(hostId) ?: return
        workspace.close()
        child.cancel()
    }
}
