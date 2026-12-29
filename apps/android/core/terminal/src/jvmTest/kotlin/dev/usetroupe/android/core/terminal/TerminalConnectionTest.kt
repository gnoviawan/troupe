package dev.usetroupe.android.core.terminal

import dev.usetroupe.android.core.model.AuthDevice
import dev.usetroupe.android.core.model.AuthHost
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceAuthCapabilities
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.core.net.ws.ConnectionState
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.HostRoute
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.RouteTarget
import dev.usetroupe.android.core.net.ws.SiblingChannel
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonPrimitive

@OptIn(ExperimentalCoroutinesApi::class)
class TerminalConnectionTest {
    private val host = FakeTerminalHost()
    private val route = HostRoute.Direct("wss://host.example")

    private fun TestScope.connect(
        channel: SiblingChannel = host.device("a"),
        routes: Flow<HostRoute?> = MutableStateFlow<HostRoute?>(route),
    ): TerminalConnection =
        TerminalConnection(
            channel,
            routes,
            dispatcher = StandardTestDispatcher(testScheduler),
            random = Random(7),
        )

    private suspend fun TestScope.spawned(connection: TerminalConnection): TerminalSession {
        val result = async { connection.spawn("e2e-alpha", 80, 24) }
        advanceUntilIdle()
        return (result.await()).ok().also { advanceUntilIdle() }
    }

    private fun TerminalSession.rowTexts(): List<String> = screen.value.lines.map { it.text }

    @Test
    fun signsInOnTheTerminalCarrierWithTheStoredCredential() = runTest {
        val connection = connect()
        advanceUntilIdle()
        assertEquals(TerminalLinkState.Live(write = true), connection.state.value)
        assertEquals(listOf("wss://host.example/terminal/ws"), host.urls)
        assertTrue(host.signatureFailures.isEmpty(), "the signature verifies against the terminal/ws transcript")
        val auth = host.requests("authenticate").single().payload
        assertEquals("cred-a", auth["credential"]?.jsonPrimitive?.content)
        assertEquals("2", auth["version"]?.jsonPrimitive?.content)
        connection.close()
    }

    @Test
    fun spawnAttachEchoResizeAndExit() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = spawned(connection)
        val spawn = host.requests("spawn").single()
        assertTrue(spawn.commandId != null, "spawn is ledgered")
        assertEquals("e2e-alpha", spawn.payload["projectId"]?.jsonPrimitive?.content)
        val attach = host.requests("attach").single().payload
        assertEquals("c".repeat(64), attach["claim"]?.jsonPrimitive?.content)
        assertEquals(TerminalStatus.Live, session.screen.value.status)

        host.emit("$ ")
        session.input("echo hello\r")
        advanceUntilIdle()
        assertEquals("echo hello\r", host.requests("write").single().payload["data"]?.jsonPrimitive?.content)
        assertTrue("hello" in session.rowTexts(), "the command's output is a row of its own: ${session.rowTexts()}")

        session.resize(100, 30)
        advanceUntilIdle()
        val resize = host.requests("resize").single().payload
        assertEquals(100, resize["cols"]?.jsonPrimitive?.content?.toInt())
        assertEquals(30, resize["rows"]?.jsonPrimitive?.content?.toInt())
        assertEquals(100 to 30, session.screen.value.cols to session.screen.value.rows)
        assertEquals(30, session.screen.value.lines.size)

        session.input("exit\r")
        advanceUntilIdle()
        assertEquals(TerminalStatus.Exited(0, null), session.screen.value.status)
        connection.close()
    }

    @Test
    fun whatIsAskedBeforeTheRouteIsKnownWaitsForIt() = runTest {
        val routes = MutableSharedFlow<HostRoute?>(replay = 1)
        val connection = connect(routes = routes)
        val spawned = async { connection.spawn("e2e-alpha", 80, 24) }
        runCurrent()
        assertTrue(spawned.isActive, "nobody has said yet that the computer is away")
        routes.emit(route)
        advanceUntilIdle()
        val terminal = spawned.await().ok()
        assertEquals(TerminalStatus.Live, terminal.screen.value.status)

        val routesOfB = MutableSharedFlow<HostRoute?>(replay = 1)
        val second = connect(host.device("b"), routesOfB)
        val joined = async { second.join("e2e-alpha", terminal.terminalId, 80, 24) }
        runCurrent()
        assertTrue(joined.isActive)
        routesOfB.emit(route)
        advanceUntilIdle()
        joined.await().ok()
        connection.close()
        second.close()
    }

    @Test
    fun whatIsAskedOfAComputerThatIsAwayFailsAtOnce() = runTest {
        val routes = MutableSharedFlow<HostRoute?>(replay = 1)
        val connection = connect(routes = routes)
        val waiting = async { connection.spawn("e2e-alpha", 80, 24) }
        runCurrent()
        routes.emit(null)
        runCurrent()
        assertTrue(waiting.isCompleted)
        assertEquals(WsResult.Failed(RequestFailure.NotConnected), waiting.await())
        assertEquals(TerminalLinkState.Offline, connection.state.value)

        val later = async { connection.spawn("e2e-alpha", 80, 24) }
        runCurrent()
        assertTrue(later.isCompleted)
        assertEquals(WsResult.Failed(RequestFailure.NotConnected), later.await())
        assertTrue(host.requests("spawn").isEmpty())
        connection.close()
    }

    @Test
    fun onlyOutputThatArrivesNowHasATime() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = spawned(connection)
        assertEquals(null, session.screen.value.lastOutputAtMs)
        host.emit("ready")
        advanceUntilIdle()
        assertTrue(session.screen.value.lastOutputAtMs != null)

        val second = connect(host.device("b"))
        advanceUntilIdle()
        val joined = async { second.join("e2e-alpha", session.terminalId, 80, 24) }
        advanceUntilIdle()
        val screen = joined.await().ok().also { advanceUntilIdle() }.screen.value
        assertTrue(screen.lines.any { it.text == "ready" })
        assertEquals(null, screen.lastOutputAtMs, "nobody knows when replayed output was written")
        connection.close()
        second.close()
    }

    @Test
    fun aRestoredTerminalDrawsItsSavedOutputFirstAndClearKeepsOnlyTheCursorRow() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val result = async { connection.spawn("e2e-alpha", 80, 24, preface = "saved one\r\nsaved two\r\n") }
        advanceUntilIdle()
        val session = result.await().ok().also { advanceUntilIdle() }
        host.emit("$ ")
        advanceUntilIdle()
        assertEquals(listOf("saved one", "saved two", "$"), session.rowTexts().take(3))
        assertEquals("/bin/bash", session.screen.value.shell)

        session.clear()
        advanceUntilIdle()
        assertEquals("$", session.rowTexts().first())
        assertEquals(0, session.screen.value.cursor.row)
        assertEquals(0, session.screen.value.scrollbackLines)
        connection.close()
    }

    @Test
    fun reconnectReattachesFromTheCursorAndResendsTheUnansweredWrite() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = spawned(connection)
        host.emit("first\r\n")
        host.emit("$ ")
        advanceUntilIdle()
        host.answerWrites = false
        session.input("ls\r")
        advanceUntilIdle()
        val firstWrite = host.requests("write").single()
        host.conns.last().drop(1001)
        runCurrent()
        assertIs<TerminalLinkState.Reconnecting>(connection.state.value)
        host.emit("\r\nwhile away\r\n")
        host.answerWrites = true
        advanceUntilIdle()

        assertEquals(TerminalLinkState.Live(write = true), connection.state.value)
        val reattach = host.requests("attach").last()
        assertEquals(1, reattach.conn)
        assertEquals(2L, reattach.payload["lastSeq"]?.jsonPrimitive?.content?.toLong())
        assertEquals(host.logEpoch, reattach.payload["logEpoch"]?.jsonPrimitive?.content)
        val resent = host.requests("write").last()
        assertEquals(1, resent.conn)
        assertEquals(firstWrite.commandId, resent.commandId, "the resend carries the same commandId")
        val rows = session.rowTexts()
        assertEquals(1, rows.count { it == "first" }, "replayed output is not drawn twice: $rows")
        assertTrue("while away" in rows, "output made while disconnected arrives in the replay: $rows")
        assertEquals(TerminalStatus.Live, session.screen.value.status)
        connection.close()
    }

    @Test
    fun aKillAskedWhileTheSocketIsAwayIsDoneAndAnsweredOnTheNextOne() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = spawned(connection)
        host.conns.last().drop(1001)
        runCurrent()
        val killed = async { session.kill("e2e-alpha") }
        runCurrent()
        assertTrue(killed.isActive)
        assertTrue(host.requests("kill").isEmpty())

        advanceUntilIdle()
        assertTrue(killed.await())
        assertEquals(listOf("attach", "kill"), host.requests.filter { it.conn == 1 && it.type != "authenticate" }.map { it.type })
        connection.close()
    }

    @Test
    fun aKillNoComputerCanAnswerIsNotDone() = runTest {
        val routes = MutableStateFlow<HostRoute?>(route)
        val connection = TerminalConnection(host.device("a"), routes, dispatcher = StandardTestDispatcher(testScheduler), random = Random(7))
        advanceUntilIdle()
        val session = spawned(connection)
        routes.value = null
        advanceUntilIdle()
        val killed = async { session.kill("e2e-alpha") }
        advanceUntilIdle()
        assertEquals(false, killed.await())
        connection.close()
    }

    /** The phone was away while another device listed the terminal, so its claim is refused when it is back. */
    private fun TestScope.lost(session: TerminalSession): TerminalSession {
        host.rotateClaims()
        host.conns.last().drop(1001)
        advanceUntilIdle()
        return session.also { assertIs<TerminalStatus.Lost>(it.screen.value.status) }
    }

    @Test
    fun aLostTerminalTheComputerStillRunsIsEndedWithANewClaim() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = lost(spawned(connection))
        val before = host.requests.size
        val killed = async { session.kill("e2e-alpha") }
        advanceUntilIdle()
        assertTrue(killed.await())
        assertEquals(listOf("list_preserved", "attach", "kill", "detach"), host.requests.drop(before).map { it.type })
        assertEquals("d".repeat(64), host.requests("attach").last().payload["claim"]?.jsonPrimitive?.content)
        connection.close()
    }

    @Test
    fun aLostTerminalTheComputerNoLongerHasCountsAsEnded() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = lost(spawned(connection))
        host.keeps = false
        val killed = async { session.kill("e2e-alpha") }
        advanceUntilIdle()
        assertTrue(killed.await())
        assertTrue(host.requests("kill").isEmpty())
        connection.close()
    }

    @Test
    fun aKillWhoseClaimIsRefusedOnTheNextSocketStillEndsTheTerminal() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = spawned(connection)
        host.rotateClaims()
        host.conns.last().drop(1001)
        runCurrent()
        val killed = async { session.kill("e2e-alpha") }
        advanceUntilIdle()
        assertTrue(killed.await())
        assertEquals(listOf("attach", "kill", "list_preserved", "attach", "kill", "detach"), host.requests.filter { it.conn == 1 && it.type != "authenticate" }.map { it.type })
        connection.close()
    }

    @Test
    fun aKillIsTakenBackWhenTheComputerStaysAway() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = spawned(connection)
        host.reachable = false
        host.conns.last().drop(1001)
        runCurrent()
        val killed = async { session.kill("e2e-alpha") }
        advanceTimeBy(31_000)
        assertFalse(killed.await())

        host.reachable = true
        advanceUntilIdle()
        assertEquals(TerminalStatus.Live, session.screen.value.status)
        assertTrue(host.requests("kill").isEmpty())
        connection.close()
    }

    @Test
    fun aKillThePhoneSleptOnIsNotSentWhenItWakes() = runTest {
        var now = 0L
        val connection = TerminalConnection(
            host.device("a"),
            MutableStateFlow<HostRoute?>(route),
            dispatcher = StandardTestDispatcher(testScheduler),
            random = Random(7),
            now = { now },
        )
        advanceUntilIdle()
        val session = spawned(connection)
        host.conns.last().drop(1001)
        runCurrent()
        val killed = async { session.kill("e2e-alpha") }
        runCurrent()
        now += 60_000
        advanceUntilIdle()
        assertFalse(killed.await())
        assertEquals(TerminalStatus.Live, session.screen.value.status)
        assertTrue(host.requests("kill").isEmpty())
        connection.close()
    }

    @Test
    fun aKillThePersonGaveUpOnIsTakenBack() = runTest {
        val connection = connect()
        advanceUntilIdle()
        val session = spawned(connection)
        host.conns.last().drop(1001)
        runCurrent()
        val killed = async { session.kill("e2e-alpha") }
        runCurrent()
        killed.cancel()
        advanceUntilIdle()
        assertEquals(TerminalStatus.Live, session.screen.value.status)
        assertTrue(host.requests("kill").isEmpty())
        connection.close()
    }

    @Test
    fun aHoleInTheSequenceReattaches() = runTest {
        val connection = connect()
        advanceUntilIdle()
        spawned(connection)
        host.conns.last().push(host.dataFrame(5, "skipped".encodeToByteArray()))
        advanceUntilIdle()
        assertEquals(2, host.requests("attach").size)
        assertEquals(0L, host.requests("attach").last().payload["lastSeq"]?.jsonPrimitive?.content?.toLong())
        connection.close()
    }

    @Test
    fun aSecondDeviceJoinsTheSamePty() = runTest {
        val phone = connect(host.device("phone"))
        val tablet = connect(host.device("tablet"))
        advanceUntilIdle()
        val first = spawned(phone)
        host.emit("$ ")
        first.input("echo one\r")
        advanceUntilIdle()

        val joined = async { tablet.join("e2e-alpha", host.terminalId, 80, 24) }
        advanceUntilIdle()
        val second = (joined.await()).ok()
        advanceUntilIdle()
        val listed = host.requests("list_preserved").single().payload
        assertEquals(host.terminalId, listed["terminalId"]?.jsonPrimitive?.content, "the listing is narrowed to the one terminal")
        assertTrue("one" in second.rowTexts(), "the replay shows what the first device ran: ${second.rowTexts()}")

        second.input("echo two\r")
        advanceUntilIdle()
        assertEquals(setOf(0, 1), host.requests("write").map { it.conn }.toSet())
        assertTrue("two" in first.rowTexts(), "both devices see the same PTY: ${first.rowTexts()}")
        phone.close()
        tablet.close()
    }

    @Test
    fun aViewOnlyDeviceSendsNoInput() = runTest {
        host.write = false
        val connection = connect()
        advanceUntilIdle()
        assertEquals(TerminalLinkState.Live(write = false), connection.state.value)
        val session = connection.open(host.terminalId, host.issueClaim(), 80, 24)
        advanceUntilIdle()
        assertEquals(TerminalStatus.Live, session.screen.value.status)
        session.input("rm -rf /\r")
        session.resize(120, 40)
        advanceUntilIdle()
        assertTrue(host.requests("write").isEmpty())
        assertTrue(host.requests("resize").isEmpty())
        assertTrue(session.screen.value.readOnly)
        connection.close()
    }

    @Test
    fun aRefusedSignInStopsRetrying() = runTest {
        host.refuseAuth = "AUTH_REVOKED"
        val connection = connect()
        advanceUntilIdle()
        assertEquals(TerminalLinkState.Unavailable(RefusalReason.Revoked("AUTH_REVOKED")), connection.state.value)
        advanceTimeBy(60_000)
        assertEquals(1, host.urls.size)
        connection.close()
    }

    @Test
    fun theRelayCarriesTerminalWsInsideTheSameChannel() {
        val channel = host.device("a")
        assertEquals(
            RouteTarget.Socket("wss://connect.usetroupe.dev/v1/relay/host-1/terminal/ws", emptyMap(), relay = true),
            channel.target(HostRoute.Relay("host-1", "https://connect.usetroupe.dev")),
        )
        assertEquals(
            RouteTarget.Socket("wss://host.example:8443/terminal/ws", emptyMap(), relay = false),
            channel.target(HostRoute.Direct("https://host.example:8443/some/page?x=1")),
        )
    }

    @Test
    fun theTerminalFollowsTheConnectedRouteAndIgnoresBlips() = runTest {
        val lan = HostRoute.Direct("https://192.168.1.20:7681")
        val relay = HostRoute.Relay("host-1", "https://connect.usetroupe.dev")
        val followed = flowOf(
            // Not started yet: the app still looks for a way to the computer.
            ConnectionState.Offline,
            ConnectionState.Connecting,
            connected(lan),
            ConnectionState.Reconnecting(1, DisconnectReason.Silent, 500),
            connected(lan),
            connected(relay),
            ConnectionState.Refused(RefusalReason.NoCredential),
        ).followedRoute().toList()
        assertEquals(listOf(lan, relay, null), followed)
        assertEquals(listOf(lan, null), flowOf(connected(lan), ConnectionState.Offline).followedRoute().toList())
    }

    private fun connected(route: HostRoute) = ConnectionState.Connected(
        route,
        write = true,
        session = AuthenticatedSession(
            host = AuthHost("host-1", "Fixture host", host.identity.publicSpki, 1),
            device = AuthDevice(DeviceId("device-a"), DeviceApproval.Approved, DeviceAccess.FullControl),
            capabilities = DeviceAuthCapabilities(write = true, hostLocal = false),
            historyMode = null,
            runtimePolicy = null,
            routes = emptyList(),
        ),
    )
}
