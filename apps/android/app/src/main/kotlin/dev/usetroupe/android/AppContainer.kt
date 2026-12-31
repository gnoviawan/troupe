package dev.usetroupe.android

import dev.usetroupe.android.connect.ClientConnectGateway
import dev.usetroupe.android.connect.SignInCoordinator
import dev.usetroupe.android.core.data.cache.ChatCache
import dev.usetroupe.android.core.data.domain.CachedOfflineChats
import dev.usetroupe.android.core.data.domain.ChatCacheTranscriptCache
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.push.DataStorePushSettings
import dev.usetroupe.android.core.data.session.DataStoreAppearanceSettings
import dev.usetroupe.android.core.data.session.DataStoreConnectionSettings
import dev.usetroupe.android.core.data.session.DataStoreDictationSettings
import dev.usetroupe.android.core.data.session.DataStoreLaunchPicksStore
import dev.usetroupe.android.core.data.session.DataStoreModelUsesStore
import dev.usetroupe.android.core.data.session.HostConnectionFactory
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.data.session.RepositoryHostCredentialStore
import dev.usetroupe.android.core.data.session.RoomSessionStore
import dev.usetroupe.android.core.data.session.asHostDirectory
import dev.usetroupe.android.core.data.session.SignInAgents
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.model.platform.randomUuid
import dev.usetroupe.android.core.net.connect.ConnectClient
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.ws.DeviceIdentity
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.hosts.HostsController
import dev.usetroupe.android.nav.AppStateStore
import dev.usetroupe.android.notifications.ManagerHostReach
import dev.usetroupe.android.notifications.ManagerSockets
import dev.usetroupe.android.notifications.Notifications
import dev.usetroupe.android.notifications.phoneNotifications
import dev.usetroupe.android.platform.PhoneServices
import dev.usetroupe.android.platform.ioDispatcher
import dev.usetroupe.android.session.AppSessions
import dev.usetroupe.android.session.HostSnapshotFiles
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.PendingEnrollments
import dev.usetroupe.android.session.ProjectIconFiles
import dev.usetroupe.android.terminal.DataStoreTerminalNotes
import dev.usetroupe.android.terminal.HostTerminals
import dev.usetroupe.android.terminal.TerminalNotes
import dev.usetroupe.android.terminal.TerminalPort
import dev.usetroupe.android.ui.replyMediaLoader
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

/** The store of what the user chose and last picked, and the one of the push messages. */
private const val SETTINGS = "settings"
private const val PUSH = "push"

/**
 * The app graph, built once on the main thread. Hand-written: one [HostSessionManager], one Connect
 * client and one database, over what [phone] gives.
 */
class AppContainer(phone: PhoneServices) : AppGraph {
    /** Main-thread scope for the domain repositories (they are dispatcher-confined) and controllers. */
    val appScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val db = phone.database
    private val hostKeys = phone.hostKeys
    val hostRepository = HostRepository(db, phone.secrets, hostKeys)
    val connectSessions = phone.connectSessions
    private val chatCache = ChatCache(db)
    override val offlineChats = CachedOfflineChats(chatCache)
    /** Out of the phone's backup, like the cached chats. */
    private val files = phone.privateFolder
    private val snapshots = HostSnapshotFiles(files / "host_lists")
    private val projectIcons = ProjectIconFiles(files / "project_icons")
    override val appState = AppStateStore(phone.preferences("app_state"))

    /** One small DataStore read at start: the socket needs the install id before any connect. */
    private val installId = DeviceId(runBlocking(ioDispatcher) { phone.installIds.installId() })
    private val clientInstanceId = randomUuid()

    /** Read before the first frame, so the app opens in the chosen theme. */
    override val appearance = runBlocking(ioDispatcher) { DataStoreAppearanceSettings.load(phone.preferences(SETTINGS)) }

    /** Read before the manager starts, so the first socket already follows the user's choice. */
    override val settings = runBlocking(ioDispatcher) { DataStoreConnectionSettings.load(phone.preferences(SETTINGS)) }
    override val dictation = runBlocking(ioDispatcher) { DataStoreDictationSettings.load(phone.preferences(SETTINGS)) }
    override val launchPicks = runBlocking(ioDispatcher) { DataStoreLaunchPicksStore.load(phone.preferences(SETTINGS)) }
    override val modelUses = runBlocking(ioDispatcher) { DataStoreModelUsesStore.load(phone.preferences(SETTINGS)) }

    private val credentials = RepositoryHostCredentialStore(hostRepository, db, hostKeys, installId)
    val enrollments = PendingEnrollments()

    private val foreground = phone.foreground
    private val sockets = phone.sockets

    val manager = HostSessionManager(
        directory = hostRepository.asHostDirectory(),
        credentials = credentials,
        store = RoomSessionStore(db),
        connections = HostConnectionFactory { pin, route, store, enrollment ->
            HostConnection(
                pin = pin,
                route = route,
                identity = DeviceIdentity(
                    signer = hostKeys.signer(pin.hostId),
                    installId = installId,
                    clientInstanceId = clientInstanceId,
                    name = phone.about.deviceName,
                ),
                credentials = store,
                enrollment = enrollment,
                sockets = sockets,
                logLabel = if (enrollment === EnrollmentSource.None) "probe" else "session",
            )
        },
        foreground = foreground,
        networks = phone.networks,
        enrollment = enrollments,
        relayBearer = {
            connectSessions.load()
                ?.takeUnless { it.isExpiredAt(epochMillis()) }
                ?.let { RelayBearer(it.sessionToken, it.connectUrl) }
        },
        allowCleartextDirect = settings.allowCleartextDirect,
    )

    override val terminals: TerminalPort = HostTerminals(manager, foreground, appScope)

    override val terminalNotes: TerminalNotes = DataStoreTerminalNotes(phone.preferences("terminal_notes"))

    private val gateway = ClientConnectGateway(ConnectClient(http = phone.http))

    override val sessions = AppSessions(
        manager = manager,
        cacheFor = { hostId -> ChatCacheTranscriptCache(chatCache, hostId) },
        snapshots = snapshots,
        projectIcons = projectIcons,
        signIns = runBlocking(ioDispatcher) { SignInAgents.load(phone.preferences(SETTINGS)) },
        scope = appScope,
    )

    override val media = replyMediaLoader(sessions, phone.webMedia, phone.videoReader)

    override val drafts = DraftKeeper(FileDraftStore(files / "drafts"), appScope, drop = manager::drop).also { it.follow(sessions.workspace) }

    override val hosts = HostsController(
        repository = hostRepository,
        credentials = credentials,
        sessions = connectSessions,
        gateway = gateway,
        enrollments = enrollments,
        manager = manager,
        hostKeys = hostKeys,
        http = phone.http,
        sockets = sockets,
        scope = appScope,
        beforeRemove = { notifications.forget(it) },
        beforeSignOut = { notifications.signOut() },
    )

    override val notifications: Notifications = phoneNotifications(
        saved = hostRepository,
        board = phone.board,
        settings = runBlocking(ioDispatcher) { DataStorePushSettings.load(phone.preferences(PUSH)) },
        transport = phone.push,
        reach = ManagerHostReach(ManagerSockets(manager), paired = credentials::isEnrolled, scope = appScope),
        hosts = hosts,
        sessions = sessions,
        foreground = foreground.foreground,
        scope = appScope,
        canAskToUnlock = phone.canAskToUnlock,
        keepAwake = phone::keepAwake,
    )

    init {
        appScope.launch {
            hosts.hosts.filterNotNull().map { saved -> saved.map { it.hostId } }.distinctUntilChanged().collect {
                snapshots.keepOnly(it)
                projectIcons.keepOnly(it)
                launchPicks.keepOnly(it)
                modelUses.keepOnly(it)
                media.keepOnly(it)
            }
        }
        appScope.launch { hostRepository.followLastSeen(sessions.links.map { links -> links.filterValues { it is LinkState.Connected }.keys }) }
        drafts.followComputers(hosts.hosts.filterNotNull().map { saved -> saved.mapTo(HashSet()) { it.hostId } })
    }

    override val signIn = SignInCoordinator(gateway = gateway, sink = hosts, scope = appScope)

    override val signInUrls: Flow<String> get() = signIn.openUrl
}
