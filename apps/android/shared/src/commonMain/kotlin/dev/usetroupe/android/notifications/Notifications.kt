package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.data.push.PushSettings
import dev.usetroupe.android.core.data.push.RejectOutcome
import dev.usetroupe.android.core.data.push.TurnEnd
import dev.usetroupe.android.core.data.push.needsYou
import dev.usetroupe.android.core.data.push.rejectRequest
import dev.usetroupe.android.core.data.push.requestTitle
import dev.usetroupe.android.core.data.push.turnEnd
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.PushKind
import dev.usetroupe.android.core.model.PushPayload
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.platform.nameUuid
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** What the Notifications page shows. */
data class NotificationsState(
    val choices: NotificationChoices = NotificationChoices(),
    /** Android lets the app show notifications. */
    val allowed: Boolean = false,
    /** Something on this phone can receive messages for the app. */
    val available: Boolean = true,
    /** By host id; a computer that is not here was not asked yet. */
    val computers: Map<String, ComputerPush> = emptyMap(),
)

/** "Tell me when a chat needs me", also while the app is closed. */
interface Notifications {
    val state: StateFlow<NotificationsState>

    fun setChoices(choices: NotificationChoices)

    /** The user came back from the permission question or the phone's settings. */
    fun recheck()

    /** Asks every computer again that cannot send yet. */
    fun retry()

    /** The chat the app draws now, or null; it needs no notification. */
    fun showing(place: ChatPlace?)

    /** [hostId] is about to be forgotten. */
    suspend fun forget(hostId: String)

    /** The account leaves this phone: every kind goes off, and every computer is told. */
    suspend fun signOut()

    fun onEndpoint(hostId: String, subscription: PushSubscription)

    fun onRegistrationFailed(hostId: String)

    fun onUnregistered(hostId: String)

    fun onMessage(hostId: String, json: String)

    /** Reject on [key]'s notification, which names the chat [title]; [done] runs when nothing is left to do. */
    fun reject(key: NoticeKey, title: String, done: () -> Unit)

    /** No push: the benchmark graphs. */
    object None : Notifications {
        override val state: StateFlow<NotificationsState> = MutableStateFlow(NotificationsState(available = false))

        override fun setChoices(choices: NotificationChoices) = Unit

        override fun recheck() = Unit

        override fun retry() = Unit

        override fun showing(place: ChatPlace?) = Unit

        override suspend fun forget(hostId: String) = Unit

        override suspend fun signOut() = Unit

        override fun onEndpoint(hostId: String, subscription: PushSubscription) = Unit

        override fun onRegistrationFailed(hostId: String) = Unit

        override fun onUnregistered(hostId: String) = Unit

        override fun onMessage(hostId: String, json: String) = Unit

        override fun reject(key: NoticeKey, title: String, done: () -> Unit) = done()
    }
}

/**
 * [Notifications] over the push service, the saved computers and the phone's notification board.
 *
 * - **Subscriptions** follow the choices: with one kind on, every computer gets this phone's
 *   endpoint, a connected one at once and another over a connection opened for it. With all kinds
 *   off, or Android's permission gone, every subscription ends.
 * - **A message** becomes a notification unless its chat is on screen. What an older computer leaves
 *   out of it (the command, how a turn ended) the phone reads over a connection of its own.
 * - **A notification goes away** when its chat is opened here, when Reject answered it, when a
 *   connected computer says the chat no longer waits, and when a turn ended and nothing waits.
 *
 * [scope] is the main thread's: every mutable field lives there.
 */
class PushNotifications(
    private val settings: PushSettings,
    private val board: NoticeBoard,
    private val transport: PushTransport,
    private val reach: HostReach,
    private val hosts: HostsPort,
    sessions: SessionPort,
    private val foreground: StateFlow<Boolean>,
    private val scope: CoroutineScope,
    private val canAskToUnlock: Boolean,
    /** Where slow calls to the phone run: they touch the package manager, the Keystore and a database. */
    private val background: CoroutineDispatcher,
    /** The computer lets this phone look and nothing else. */
    private val viewOnly: suspend (hostId: String) -> Boolean,
    /** Keeps a sleeping phone awake until it is closed, or for as long as one message may take. */
    private val keepAwake: () -> AutoCloseable,
    private val registry: PushRegistry = PushRegistry(settings, transport, reach, background),
) : Notifications {
    private data class Phone(val allowed: Boolean, val available: Boolean)

    /** Null until it was asked, which it is only when someone wants to know. */
    private val phone = MutableStateFlow<Phone?>(null)
    private val phoneAsks = Channel<Unit>(Channel.CONFLATED)
    private val onScreen = MutableStateFlow<ChatPlace?>(null)

    /** The end that is news in each chat. A newer end, a new request and opening the chat make it old. */
    private val newestEnd = mutableMapOf<ChatPlace, String>()

    /** Requests this phone showed before their own message came: that one makes no second sound. */
    private val toldEarly = mutableSetOf<NoticeKey>()
    private val syncing = mutableSetOf<String>()

    /** Someone asked for a computer that was being synced: look again once that is over. */
    private var askedMeanwhile = false

    /** Computers that were called once without an open connection, so a closed laptop is not called again and again. */
    private val called = mutableSetOf<String>()

    /** Computers whose current connection was looked at: one that comes back may have a newer Troupe. */
    private var looked = emptySet<String>()

    /** Computers this phone said goodbye to. They stay in the list for a moment, or until they are paired again. */
    private val leaving = mutableSetOf<String>()

    /** The kinds [called] was called for. */
    private var calledFor: List<PushKind>? = null

    override val state: StateFlow<NotificationsState> =
        combine(settings.choices, phone, registry.computers) { choices, phone, computers ->
            NotificationsState(choices, allowed = phone?.allowed ?: false, available = phone?.available ?: true, computers)
        }.stateIn(scope, SharingStarted.Eagerly, NotificationsState(settings.choices.value))

    init {
        scope.launch {
            for (ask in phoneAsks) phone.value = withContext(background) { Phone(allowed = board.allowed, available = transport.available()) }
        }
        scope.launch {
            settings.choices.map { it.any }.distinctUntilChanged().collect { on -> if (on) recheck() }
        }
        scope.launch {
            foreground.collect { visible -> if (visible && settings.choices.value.any) recheck() }
        }
        scope.launch {
            combine(settings.choices, phone, hosts.hosts.filterNotNull(), reach.connected) { _, _, _, _ -> wanted() }
                .filterNotNull().collect(::follow)
        }
        scope.launch {
            combine(onScreen, foreground) { place, visible -> place.takeIf { visible } }.filterNotNull().collect { place ->
                newestEnd -= place
                toldEarly.removeAll { it.place == place }
                clear { it.place == place }
            }
        }
        scope.launch { calmAgain(sessions).collect(::clearAnswered) }
    }

    /** Subscriptions should stand. Null while the phone was not asked yet: that is no reason to end one. */
    private fun wanted(): Boolean? = if (settings.choices.value.any) phone.value?.allowed else false

    override fun setChoices(choices: NotificationChoices) {
        scope.launch { settings.setChoices(choices) }
    }

    override fun recheck() {
        phoneAsks.trySend(Unit)
    }

    override fun retry() {
        called.clear()
        looked = emptySet()
        wanted()?.let(::follow)
    }

    override fun showing(place: ChatPlace?) {
        onScreen.value = place
    }

    override suspend fun forget(hostId: String) {
        leaving += hostId
        clear { it.place.hostId == hostId }
        registry.drop(hostId, tellComputer = hostId in reach.connected.value)
    }

    override suspend fun signOut() {
        try {
            coroutineScope {
                settings.registrations.value.keys.forEach { launch { forget(it) } }
            }
        } finally {
            withContext(NonCancellable) {
                settings.setChoices(settings.choices.value.copy(needsYou = false, problems = false, finished = false))
            }
        }
    }

    override fun onEndpoint(hostId: String, subscription: PushSubscription) {
        scope.launch { if (registry.onEndpoint(hostId, subscription)) sync(hostId) }
    }

    override fun onRegistrationFailed(hostId: String) {
        // The push library calls from a thread of its own.
        scope.launch { registry.onRefused(hostId) }
    }

    override fun onUnregistered(hostId: String) {
        scope.launch { registry.onEnded(hostId) }
    }

    override fun onMessage(hostId: String, json: String) {
        // The registration says which computer it is; the message only repeats it.
        val message = PushPayload.decode(json)?.copy(hostId = hostId) ?: return
        // Taken here and not in the coroutine: the phone may sleep before that starts.
        val awake = keepAwake()
        scope.launch { awake.use { receive(message) } }
    }

    override fun reject(key: NoticeKey, title: String, done: () -> Unit) {
        val (place, requestId) = key
        if (place.chatId == null || requestId == null) return done()
        // The same press twice is one command for the host.
        val command = CommandId(nameUuid("$requestId/reject".encodeToByteArray()))
        scope.launch {
            try {
                val outcome = withTimeoutOrNull(ANSWER_MS) {
                    reach.with(place.hostId) { it.rejectRequest(SessionId(place.chatId), requestId, command) } ?: RejectOutcome.NotSent
                } ?: RejectOutcome.NotSure
                when (outcome) {
                    is RejectOutcome.Settled -> {
                        board.clear(key)
                        showWaiting(place, title, outcome.others)
                    }
                    RejectOutcome.NotSent -> show(Notice(key, NoticeChannel.NeedsYou, title, NoticeText.NOT_SENT), quiet = true)
                    RejectOutcome.NotSure -> show(Notice(key, NoticeChannel.NeedsYou, title, NoticeText.NOT_SURE), quiet = true)
                }
            } finally {
                done()
            }
        }
    }

    /** Requests of a chat that have no notification: the host leaves messages out when many come at once. */
    private suspend fun showWaiting(place: ChatPlace, title: String, requests: List<SessionEvent.PermissionRequested>) {
        val missing = requests.filter { NoticeKey(place, it.requestId) !in board.standing() }
        val context = if (missing.isEmpty()) return else contextOf(place.hostId) ?: return
        missing.forEach { request ->
            val message = PushPayload(PushPayload.VERSION, request.requestId, place.hostId, place.chatId, PushKind.PermissionNeeded, title, body = "")
            NoticeMapper.map(message, context, request = request.toolCall.title)?.let { if (show(it)) toldEarly += it.key }
        }
    }

    /** Null for a computer this phone no longer shows. */
    private suspend fun contextOf(hostId: String): NoticeContext? {
        val saved = hosts.hosts.filterNotNull().first().filterNot { it.archived }
        val computer = saved.firstOrNull { it.hostId == hostId } ?: return null
        val choices = settings.choices.value
        val canReject = choices.rejectButton && canAskToUnlock && !withContext(background) { viewOnly(hostId) }
        return NoticeContext(choices, computer.name, manyComputers = saved.size > 1, canReject = canReject)
    }

    private suspend fun receive(message: PushPayload) {
        val context = contextOf(message.hostId) ?: return
        val place = ChatPlace(message.hostId, message.chatId)
        if (message.kind == PushKind.TurnFinished) ended(message, place, context) else waits(message, place, context)
    }

    private suspend fun waits(message: PushPayload, place: ChatPlace, context: NoticeContext) {
        val first = NoticeMapper.map(message, context) ?: return
        val chatId = place.chatId
        // Shown already, and answered or swiped away since.
        if (first.key in toldEarly && first.key !in board.standing()) return
        // The chat works again, so how its last turn ended is old news.
        newestEnd -= place
        if (chatId != null) board.clear(NoticeKey(place))
        if (chatId == null || !NoticeMapper.lacksCommand(message, context.choices)) {
            show(first)
        } else {
            showThenComplete(
                first,
                place.hostId,
                read = { it.requestTitle(SessionId(chatId), message.eventId) },
                // The choices may have changed while the computer was asked.
                complete = { command -> contextOf(place.hostId)?.let { NoticeMapper.map(message, it, request = command) } },
            )
        }
        // An answer given elsewhere can be faster than the message.
        if (place.hostId in reach.connected.value) clearAnswered(place)
    }

    private suspend fun ended(message: PushPayload, place: ChatPlace, context: NoticeContext) = coroutineScope<Unit> {
        launch { clearAnswered(place) }
        newestEnd[place] = message.eventId
        val chatId = place.chatId
        // "Finished" is for someone who is away; the app itself shows it to someone who is here.
        fun notice(end: TurnEnd?) = NoticeMapper.map(message, context, end)
            .takeUnless { foreground.value && (end == TurnEnd.Finished || end == null) }
        val said = TurnEnd.of(message.end)
        when {
            said != null || chatId == null -> notice(said)?.let { show(it) }
            context.choices.finished || context.choices.problems -> showThenComplete(
                // Null with only failures on: such an end shows once the computer said that it was one.
                first = notice(null),
                hostId = place.hostId,
                read = { it.turnEnd(SessionId(chatId)) },
                complete = { end -> notice(end) },
                stillNews = { newestEnd[place] == message.eventId },
            )
            else -> Unit
        }
    }

    /**
     * Takes what waited in a chat away when nothing waits there now. What the phone knows of that may
     * be older than the request, so the computer is asked, and without its word a request stays.
     */
    private suspend fun clearAnswered(place: ChatPlace) {
        val chatId = place.chatId ?: return
        val waiting = board.standing().filter { it.place == place && it.waiting != null }
        if (waiting.isEmpty()) return
        val needsYou = withTimeoutOrNull(READ_MS) { reach.with(place.hostId) { it.needsYou(SessionId(chatId)) } }
        if (needsYou == false) waiting.forEach(board::clear)
    }

    /**
     * Shows what [complete] makes of the computer's answer. When that takes longer than [SOON_MS],
     * [first] shows until then, and the answer replaces it without a second sound.
     */
    private suspend fun <T> showThenComplete(
        first: Notice?,
        hostId: String,
        read: suspend (HostLink) -> T?,
        complete: suspend (T?) -> Notice?,
        stillNews: () -> Boolean = { true },
    ) = coroutineScope<Unit> {
        val reading = async { withTimeoutOrNull(READ_MS) { reach.with(hostId) { read(it) } } }
        val slow = withTimeoutOrNull(SOON_MS) { reading.join() } == null
        val early = first?.takeIf { slow && stillNews() && show(it) }
        val notice = complete(reading.await())
        when {
            !stillNews() -> Unit
            early == null -> notice?.let { show(it) }
            // One that was opened, answered or swiped away in the meantime stays away.
            early.key !in board.standing() -> Unit
            notice == null -> board.clear(early.key)
            else -> show(notice, quiet = true)
        }
    }

    /** False when the person is looking at the chat already. */
    private fun show(notice: Notice, quiet: Boolean = false): Boolean {
        val place = notice.key.place
        if (foreground.value && place.chatId != null && place == onScreen.value) return false
        board.show(notice, quiet || notice.key in toldEarly)
        return true
    }

    private fun clear(which: (NoticeKey) -> Boolean) = board.standing().filter(which).forEach(board::clear)

    private fun follow(on: Boolean) {
        val registered = settings.registrations.value
        val connected = reach.connected.value
        looked = looked intersect connected
        val back = connected - looked
        // Only a computer that took this phone again connects again.
        leaving -= back
        if (!on) {
            called.clear()
            // A computer that is only being asked now is not registered yet.
            (registered.keys + syncing).forEach { id ->
                scope.launch {
                    registry.drop(id)
                    // Turned on again meanwhile, when it still looked registered.
                    if (wanted() == true) follow(true)
                }
            }
            return
        }
        val kinds = settings.choices.value.kinds
        if (kinds != calledFor) called.clear()
        calledFor = kinds
        looked = connected
        val saved = hosts.hosts.value ?: return
        (registered.keys - saved.map { it.hostId }.toSet()).forEach { id -> scope.launch { registry.drop(id) } }
        for (host in saved) {
            val id = host.hostId
            val push = registry.computers.value[id]
            val told = registered[id]?.tells(kinds) == true
            when {
                id in leaving -> Unit
                host.archived -> if (id in registered) scope.launch { registry.drop(id) }
                push == ComputerPush.TooOld && id !in back -> Unit
                // It may have been updated, and only now know what the list of kinds means.
                push == ComputerPush.On && told && !(foreground.value && id in back) -> Unit
                id in connected -> sync(id)
                !told && called.add(id) -> sync(id)
            }
        }
    }

    private fun sync(hostId: String) {
        if (!syncing.add(hostId)) {
            askedMeanwhile = true
            return
        }
        scope.launch {
            try {
                registry.sync(hostId)
            } finally {
                syncing -= hostId
            }
            if (askedMeanwhile) {
                askedMeanwhile = false
                wanted()?.let(::follow)
            }
        }
    }

    /** Chats with a request on the board that the computer on screen lists as not waiting. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun calmAgain(sessions: SessionPort): Flow<ChatPlace> = sessions.workspace.filterNotNull().flatMapLatest { workspace ->
        workspace.chats.map { chats -> chats.filterNot { it.needsYou }.flatMapTo(mutableSetOf()) { it.chainIds + it.id } }
            .distinctUntilChanged().transform { calm ->
                val waiting = board.standing().filter { it.waiting != null && it.place.hostId == workspace.hostId }
                waiting.map { it.place }.distinct().filter { place -> calm.any { it.value == place.chatId } }.forEach { emit(it) }
            }
    }

    private companion object {
        /** With [SOON_MS] and the drawing it stays within the ten seconds of [KeepAwake]. */
        const val READ_MS = 8_000L

        /** A computer that answers within this makes one notification, not one that changes. */
        const val SOON_MS = 700L

        /** Android stops a broadcast that runs longer than this allows for. */
        const val ANSWER_MS = 25_000L
    }
}
