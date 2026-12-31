package dev.usetroupe.android

import android.content.Context
import android.os.Build
import dev.usetroupe.android.connect.ClientConnectGateway
import dev.usetroupe.android.connect.SignInCoordinator
import dev.usetroupe.android.core.data.cache.ChatCache
import dev.usetroupe.android.core.data.crypto.AesGcmSecretCipher
import dev.usetroupe.android.core.data.crypto.AndroidKeystoreSecretKeys
import dev.usetroupe.android.core.data.crypto.KeystoreHostKeys
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.open
import dev.usetroupe.android.core.data.domain.CachedOfflineChats
import dev.usetroupe.android.core.data.domain.ChatCacheTranscriptCache
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.identity.InstallIdStore
import dev.usetroupe.android.core.data.identity.create
import dev.usetroupe.android.core.data.push.DataStorePushSettings
import dev.usetroupe.android.core.data.session.ConnectSessionStore
import dev.usetroupe.android.core.data.session.ConnectivityNetworkMonitor
import dev.usetroupe.android.core.data.session.DataStoreAppearanceSettings
import dev.usetroupe.android.core.data.session.DataStoreConnectionSettings
import dev.usetroupe.android.core.data.session.DataStoreDictationSettings
import dev.usetroupe.android.core.data.session.DataStoreLaunchPicksStore
import dev.usetroupe.android.core.data.session.DataStoreModelUsesStore
import dev.usetroupe.android.core.data.session.HostConnectionFactory
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.data.session.ProcessForegroundSignal
import dev.usetroupe.android.core.data.session.RepositoryHostCredentialStore
import dev.usetroupe.android.core.data.session.RoomSessionStore
import dev.usetroupe.android.core.data.session.TroupeDataStores
import dev.usetroupe.android.core.data.session.asHostDirectory
import dev.usetroupe.android.core.data.session.SignInAgents
import dev.usetroupe.android.core.data.session.create
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.connect.ConnectClient
import dev.usetroupe.android.core.net.connect.OkHttpTransport
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.ws.DeviceIdentity
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.OkHttpSocketFactory
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.hosts.HostsController
import dev.usetroupe.android.nav.AppStateStore
import dev.usetroupe.android.notifications.AndroidNoticeBoard
import dev.usetroupe.android.notifications.KeepAwake
import dev.usetroupe.android.notifications.ManagerHostReach
import dev.usetroupe.android.notifications.ManagerSockets
import dev.usetroupe.android.notifications.Notifications
import dev.usetroupe.android.notifications.UnifiedPushTransport
import dev.usetroupe.android.notifications.phoneNotifications
import dev.usetroupe.android.session.AppSessions
import dev.usetroupe.android.session.HostSnapshotFiles
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.PendingEnrollments
import dev.usetroupe.android.session.ProjectIconFiles
import dev.usetroupe.android.terminal.DataStoreTerminalNotes
import dev.usetroupe.android.terminal.HostTerminals
import dev.usetroupe.android.terminal.TerminalNotes
import dev.usetroupe.android.terminal.TerminalPort
import dev.usetroupe.android.ui.OkHttpWebMedia
import dev.usetroupe.android.ui.RetrieverVideoReader
import dev.usetroupe.android.ui.replyMediaLoader
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okio.Path.Companion.toOkioPath

/**
 * The app graph, built once in [TroupeApplication.onCreate] on the main thread. Hand-written:
 * one [HostSessionManager], one Connect client, one database, one OkHttp client; the network
 * callback and the process lifecycle observer are registered here and nowhere else.
 */
class AppContainer(context: Context) : AppGraph {
    private val app = context.applicationContext

    /** Main-thread scope for the domain repositories (they are dispatcher-confined) and controllers. */
    val appScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val http = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .build()

    private val db = TroupeDb.open(app)
    private val hostKeys = KeystoreHostKeys()
    val hostRepository = HostRepository(db, AesGcmSecretCipher(AndroidKeystoreSecretKeys()), hostKeys)
    val connectSessions = ConnectSessionStore.create(app)
    private val chatCache = ChatCache(db)
    override val offlineChats = CachedOfflineChats(chatCache)
    /** Out of the phone's backup, like the cached chats. */
    private val files = app.noBackupFilesDir.toOkioPath()
    private val snapshots = HostSnapshotFiles(files / "host_lists")
    private val projectIcons = ProjectIconFiles(files / "project_icons")
    override val appState = AppStateStore(TroupeDataStores.preferences(app, "app_state"))

    /** One small DataStore read at start: the socket needs the install id before any connect. */
    private val installId = DeviceId(runBlocking(Dispatchers.IO) { InstallIdStore.create(app).installId() })
    private val clientInstanceId = UUID.randomUUID().toString()

    /** Read before the first frame, so the app opens in the chosen theme. */
    override val appearance = runBlocking(Dispatchers.IO) { DataStoreAppearanceSettings.create(app) }

    /** Read before the manager starts, so the first socket already follows the user's choice. */
    override val settings = runBlocking(Dispatchers.IO) { DataStoreConnectionSettings.create(app) }
    override val dictation = runBlocking(Dispatchers.IO) { DataStoreDictationSettings.create(app) }
    override val launchPicks = runBlocking(Dispatchers.IO) { DataStoreLaunchPicksStore.create(app) }
    override val modelUses = runBlocking(Dispatchers.IO) { DataStoreModelUsesStore.create(app) }

    private val credentials = RepositoryHostCredentialStore(hostRepository, db, hostKeys, installId)
    val enrollments = PendingEnrollments()

    private val foreground = ProcessForegroundSignal()
    private val networks = ConnectivityNetworkMonitor(app).also { it.start() }
    private val sockets = OkHttpSocketFactory(http)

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
                    name = deviceName,
                ),
                credentials = store,
                enrollment = enrollment,
                sockets = sockets,
                logLabel = if (enrollment === EnrollmentSource.None) "probe" else "session",
            )
        },
        foreground = foreground,
        networks = networks,
        enrollment = enrollments,
        relayBearer = {
            connectSessions.load()
                ?.takeUnless { it.isExpiredAt(System.currentTimeMillis()) }
                ?.let { RelayBearer(it.sessionToken, it.connectUrl) }
        },
        allowCleartextDirect = settings.allowCleartextDirect,
    )

    override val terminals: TerminalPort = HostTerminals(manager, foreground, appScope)

    override val terminalNotes: TerminalNotes = DataStoreTerminalNotes(TroupeDataStores.preferences(app, "terminal_notes"))

    private val requests = OkHttpTransport(http)
    private val gateway = ClientConnectGateway(ConnectClient(http = requests))

    override val sessions = AppSessions(
        manager = manager,
        cacheFor = { hostId -> ChatCacheTranscriptCache(chatCache, hostId) },
        snapshots = snapshots,
        projectIcons = projectIcons,
        signIns = runBlocking(Dispatchers.IO) { SignInAgents.create(app) },
        scope = appScope,
    )

    override val media = replyMediaLoader(sessions, OkHttpWebMedia, RetrieverVideoReader)

    override val drafts = DraftKeeper(FileDraftStore(files / "drafts"), appScope, drop = manager::drop).also { it.follow(sessions.workspace) }

    override val hosts = HostsController(
        repository = hostRepository,
        credentials = credentials,
        sessions = connectSessions,
        gateway = gateway,
        enrollments = enrollments,
        manager = manager,
        hostKeys = hostKeys,
        http = requests,
        sockets = sockets,
        scope = appScope,
        beforeRemove = { notifications.forget(it) },
        beforeSignOut = { notifications.signOut() },
    )

    override val notifications: Notifications = phoneNotifications(
        saved = hostRepository,
        board = AndroidNoticeBoard(app),
        settings = runBlocking(Dispatchers.IO) { DataStorePushSettings.create(app) },
        transport = UnifiedPushTransport(app),
        reach = ManagerHostReach(ManagerSockets(manager), paired = credentials::isEnrolled, scope = appScope),
        hosts = hosts,
        sessions = sessions,
        foreground = foreground.foreground,
        scope = appScope,
        canAskToUnlock = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S,
        keepAwake = { KeepAwake(app) },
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
