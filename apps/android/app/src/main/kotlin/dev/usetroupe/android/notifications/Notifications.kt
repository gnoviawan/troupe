package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.push.AnswerOutcome
import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.data.push.PushSettings
import dev.usetroupe.android.core.data.push.RequestAnswer
import dev.usetroupe.android.core.data.push.TurnEnd
import dev.usetroupe.android.core.data.push.answerRequest
import dev.usetroupe.android.core.data.push.requestTitle
import dev.usetroupe.android.core.data.push.turnEnd
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.PushKind
import dev.usetroupe.android.core.model.PushPayload
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.SessionPort
import java.util.UUID
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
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

    /** A button on [place]'s notification; [done] runs when nothing is left to do. */
    fun answer(place: ChatPlace, requestId: String, answer: RequestAnswer, title: String, done: () -> Unit)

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

        override fun answer(place: ChatPlace, requestId: String, answer: RequestAnswer, title: String, done: () -> Unit) = done()
    }
}

/**
 * [Notifications] over the push service, the saved computers and the phone's notification board.
 *
 * - **Subscriptions** follow the choices: with one kind on, every computer gets this phone's
 *   endpoint, a connected one at once and another over a connection opened for it. With all kinds
 *   off, or Android's permission gone, every subscription ends.
 * - **A message** becomes a notification unless its chat is on screen. The host sends the same
 *   message for a finished and a failed turn, so the phone reads how the turn ended first.
 * - **A notification goes away** when its chat is opened here, when a button answered it, and when a
 *   connected computer says the chat no longer waits.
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
    private val registry: PushRegistry = PushRegistry(settings, transport, reach),
) : Notifications {
    private data class Phone(val allowed: Boolean, val available: Boolean)

    private val phone = MutableStateFlow(readPhone())
    private val onScreen = MutableStateFlow<ChatPlace?>(null)

    /** The newest message of each chat: reading how a turn ended must not hide what came after it. */
    private val newest = mutableMapOf<ChatPlace, String>()
    private val syncing = mutableSetOf<String>()

    /** Someone asked for a computer that was being synced: look again once that is over. */
    private var askedMeanwhile = false

    /** Computers that were called once without an open connection, so a closed laptop is not called again and again. */
    private val called = mutableSetOf<String>()

    override val state: StateFlow<NotificationsState> =
        combine(settings.choices, phone, registry.computers) { choices, phone, computers ->
            NotificationsState(choices, phone.allowed, phone.available, computers)
        }.stateIn(scope, SharingStarted.Eagerly, NotificationsState(settings.choices.value, phone.value.allowed, phone.value.available))

    init {
        scope.launch {
            foreground.collect { visible -> if (visible) recheck() }
        }
        scope.launch {
            combine(settings.choices, phone, hosts.hosts.filterNotNull(), reach.connected) { choices, phone, _, _ -> choices.any && phone.allowed }
                .collect(::follow)
        }
        scope.launch {
            combine(onScreen, foreground) { place, visible -> place.takeIf { visible } }.filterNotNull().collect(board::clear)
        }
        scope.launch { noLongerWaiting(sessions).collect(board::clear) }
    }

    override fun setChoices(choices: NotificationChoices) {
        scope.launch { settings.setChoices(choices) }
    }

    override fun recheck() {
        phone.value = readPhone()
    }

    override fun retry() {
        called.clear()
        follow(on = settings.choices.value.any && phone.value.allowed)
    }

    override fun showing(place: ChatPlace?) {
        onScreen.value = place
    }

    override suspend fun forget(hostId: String) {
        board.clearComputer(hostId)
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
        scope.launch { receive(message) }
    }

    override fun answer(place: ChatPlace, requestId: String, answer: RequestAnswer, title: String, done: () -> Unit) {
        val chatId = place.chatId ?: return done()
        // The same press twice is one command for the host.
        val command = CommandId(UUID.nameUUIDFromBytes("$requestId/$answer".encodeToByteArray()).toString())
        scope.launch {
            try {
                val outcome = withTimeoutOrNull(ANSWER_MS) {
                    reach.with(place.hostId) { it.answerRequest(SessionId(chatId), requestId, answer, command) }
                }
                when (outcome) {
                    AnswerOutcome.Answered, AnswerOutcome.NoLongerWaiting -> board.clear(place)
                    AnswerOutcome.Failed, null -> board.show(Notice(place, NoticeChannel.NeedsYou, title, NoticeText.NOT_SENT), quiet = true)
                }
            } finally {
                done()
            }
        }
    }

    private suspend fun receive(message: PushPayload) {
        val place = ChatPlace(message.hostId, message.chatId)
        newest[place] = message.eventId
        val saved = hosts.hosts.filterNotNull().first().filterNot { it.archived }
        val computer = saved.firstOrNull { it.hostId == message.hostId } ?: return
        val choices = settings.choices.value
        var end: TurnEnd? = null
        if (message.kind == PushKind.TurnFinished) {
            // Nothing waits in a chat whose turn is over.
            if (place in board.needsYou()) board.clear(place)
            if (!choices.finished && !choices.problems) return
            end = message.chatId?.let { chat -> withTimeoutOrNull(READ_MS) { reach.with(message.hostId) { it.turnEnd(SessionId(chat)) } } }
            // "Finished" is for someone who is away; the app itself shows it to someone who is here.
            if (foreground.value && (end == TurnEnd.Finished || end == null)) return
        }
        val context = NoticeContext(choices, computer.name, manyComputers = saved.size > 1, canAskToUnlock = canAskToUnlock)
        if (place.chatId != null && NoticeMapper.lacksCommand(message, choices)) return showWithCommand(message, place.chatId, context)
        showIfWanted(message, NoticeMapper.map(message, context, end))
    }

    /** Asks the chat for the command. The sound does not wait for a slow computer; the text follows. */
    private suspend fun showWithCommand(message: PushPayload, chatId: String, context: NoticeContext) = coroutineScope {
        val place = ChatPlace(message.hostId, chatId)
        val reading = async {
            withTimeoutOrNull(READ_MS) { reach.with(message.hostId) { it.requestTitle(SessionId(chatId), message.eventId) } }
        }
        val soon = withTimeoutOrNull(SOON_MS) { reading.join() } != null
        if (!soon) showIfWanted(message, NoticeMapper.map(message, context)?.copy(requestId = null, buttons = emptyList(), unsettled = true))
        val notice = NoticeMapper.map(message, context, request = reading.await())
        // One that was opened, answered or swiped away in the meantime stays away.
        if (soon || place in board.needsYou()) showIfWanted(message, notice, quiet = !soon)
    }

    private fun showIfWanted(message: PushPayload, notice: Notice?, quiet: Boolean = false) {
        val place = ChatPlace(message.hostId, message.chatId)
        val visible = foreground.value && place.chatId != null && place == onScreen.value
        if (notice != null && !visible && newest[place] == message.eventId) board.show(notice, quiet)
    }

    private fun follow(on: Boolean) {
        val registered = settings.registrations.value
        if (!on) {
            called.clear()
            // A computer that is only being asked now is not registered yet.
            (registered.keys + syncing).forEach { scope.launch { registry.drop(it) } }
            return
        }
        for (host in hosts.hosts.value.orEmpty()) {
            val id = host.hostId
            when {
                host.archived -> if (id in registered) scope.launch { registry.drop(id) }
                registry.computers.value[id] == ComputerPush.On || registry.computers.value[id] == ComputerPush.TooOld -> Unit
                id in reach.connected.value -> sync(id)
                registered[id]?.id == null && called.add(id) -> sync(id)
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
                follow(on = settings.choices.value.any && phone.value.allowed)
            }
        }
    }

    /** Chats with a standing "needs you" that the computer on screen no longer lists as waiting. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun noLongerWaiting(sessions: SessionPort): Flow<ChatPlace> = sessions.workspace.filterNotNull().flatMapLatest { workspace ->
        combine(workspace.chats, workspace.activityKnown) { chats, known ->
            if (known) chats.filterNot { it.needsYou }.flatMapTo(mutableSetOf()) { it.chainIds + it.id } else emptySet()
        }.distinctUntilChanged().transform { calm ->
            board.needsYou().forEach { place ->
                if (place.hostId == workspace.hostId && calm.any { it.value == place.chatId }) emit(place)
            }
        }
    }

    private fun readPhone() = Phone(allowed = board.allowed, available = transport.available())

    private companion object {
        /** A push message keeps the phone awake for about ten seconds. */
        const val READ_MS = 8_000L

        /** A computer that answers within this makes one notification, not one that changes. */
        const val SOON_MS = 700L

        /** Android stops a broadcast that runs longer than this allows for. */
        const val ANSWER_MS = 25_000L
    }
}
