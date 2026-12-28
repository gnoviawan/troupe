package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.push.InMemoryPushSettings
import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.data.push.RequestAnswer
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.LastTurnError
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.PushConfigReply
import dev.usetroupe.android.core.model.PushKeys
import dev.usetroupe.android.core.model.PushSubscribeReply
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.ToolCallUpdate
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.fakes.Fixtures.HOST_B
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler

/** [PushNotifications] with two computers, "Studio" ([HOST_A]) and "Laptop" ([HOST_B]), and a [board] to look at. */
class PushWorld<B : NoticeBoard>(
    scope: CoroutineScope,
    scheduler: TestCoroutineScheduler,
    val board: B,
    choices: NotificationChoices = NotificationChoices(needsYou = true),
    saved: List<String> = listOf(HOST_A),
    viewOnly: Set<String> = emptySet(),
) {
    val studio = computer("key-a", "sub-a")
    val laptop = computer("key-b", "sub-b")
    val reach = FakeReach(mapOf(HOST_A to studio, HOST_B to laptop))
    val background = Background(StandardTestDispatcher(scheduler))
    val transport = FakeTransport()
    val settings = InMemoryPushSettings(choices)
    val foreground = MutableStateFlow(false)
    val hosts = FakeHostsPort(saved.map { Fixtures.host(it, if (it == HOST_A) "Studio" else "Laptop") })
    val workspace = FakeWorkspace()
    var endpoints = 0

    /** Messages that keep the phone awake now, and how many ever did. */
    var awake = 0
    var woken = 0
    val push: PushNotifications

    init {
        // With a kind already on, the first registration comes while the constructor still runs.
        var made: PushNotifications? = null
        val early = mutableListOf<String>()
        fun arrive(hostId: String) = made?.onEndpoint(hostId, endpoint("$hostId-$endpoints")) ?: early.add(hostId)
        transport.onRegister = { arrive(it) }
        push = PushNotifications(
            settings, board, transport, reach, hosts, FakeSessions(workspace), foreground, scope,
            canAskToUnlock = true,
            background = background,
            viewOnly = { it in viewOnly },
            keepAwake = {
                awake++
                woken++
                AutoCloseable { awake-- }
            },
        )
        made = push
        early.forEach(::arrive)
    }

    fun receive(
        kind: String,
        chat: String? = "c2",
        body: String = "Approval needed: bun test",
        event: String = "e1",
        host: String = HOST_A,
        end: String? = null,
    ) {
        val chatField = chat?.let { "\"chatId\":\"$it\"," }.orEmpty()
        val endField = end?.let { ",\"end\":\"$it\"" }.orEmpty()
        push.onMessage(
            host,
            """{"v":1,"eventId":"$event","hostId":"$host",$chatField"kind":"$kind","url":"/","title":"Add dark mode","body":"$body"$endField}""",
        )
    }

    fun ended(event: String = "e9", end: String? = null) = receive("turn-finished", body = "Agent finished", event = event, end = end)

    fun reject(request: String, done: () -> Unit = {}) =
        push.answer(ChatPlace(HOST_A, "c2"), request, RequestAnswer.Reject, "Add dark mode", done)

    companion object {
        fun computer(key: String, id: String) = FakeComputer().apply {
            replies["push.config"] = PushConfigReply(key, supported = true)
            replies["push.subscribe"] = PushSubscribeReply(id)
            replies["push.unsubscribe"] = Empty
        }

        fun endpoint(name: String) = PushSubscription("https://push.example/$name", PushKeys("p", "a"))

        fun page(error: LastTurnError? = null) =
            MaterializedSessionPayload(SessionPayloadMetadata(SessionId("c2"), messageCount = 1, lastSeq = 1, lastTurnError = error), messages = emptyList())

        fun request(command: String? = null, id: String = "e1") = SessionEvent.PermissionRequested(
            agentId = AgentId("agent-1"),
            sessionId = SessionId("c2"),
            requestId = id,
            toolCall = ToolCallUpdate("tool-1", title = command),
            options = listOf(
                PermissionOption("yes-always", "Always", PermissionOptionKind.AllowAlways),
                PermissionOption("yes", "Allow", PermissionOptionKind.AllowOnce),
                PermissionOption("no", "Reject", PermissionOptionKind.RejectOnce),
            ),
        )
    }
}

/** The dispatcher slow work belongs on; [running] while a piece of it runs. */
class Background(private val dispatcher: CoroutineDispatcher) : CoroutineDispatcher() {
    var running = false
        private set

    override fun dispatch(context: CoroutineContext, block: Runnable) = dispatcher.dispatch(context) {
        running = true
        try {
            block.run()
        } finally {
            running = false
        }
    }
}
