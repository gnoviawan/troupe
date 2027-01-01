package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.session.SessionWorld.Companion.LAN
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.TUNNEL
import dev.usetroupe.android.core.data.testing.synchronizedList
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SteerPromptPayload
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/**
 * The session manager over real `HostConnection`s to an in-memory host, on virtual time. The
 * point of these tests: the user never presses Reconnect for a transient problem.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class HostSessionManagerTest {
    private val hostId = "host-a"

    private fun SessionWorld.connected(manager: HostSessionManager): HostStatus.Connected {
        val status = state(manager).status
        check(status is HostStatus.Connected) { "expected Connected, got $status" }
        return status
    }

    private fun SessionWorld.standardHost() {
        saveHost(LAN, TUNNEL)
        reach(LAN)
        reach(TUNNEL)
    }

    @Test
    fun startRacesToTheLanRouteAndRecordsItForThisNetwork() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        val seen = world.record(manager)

        manager.start(hostId)
        world.settle(500)

        world.connected(manager)
        val state = world.state(manager)
        assertEquals(LAN.url, state.route?.url)
        assertTrue(state.write)
        assertEquals(LAN.url, world.directory.hint(hostId, "net-1"))
        assertEquals(HostStatus.Connecting, seen.first())
        assertTrue(seen.last() is HostStatus.Connected)
        assertFalse(seen.any { it.needsUserAction })
        manager.close()
        world.settle()
    }

    @Test
    fun pairingStartsTheHostTwiceButOpensOneConnection() = runTest {
        val world = SessionWorld(this).apply {
            standardHost()
            directory.readDelayMs = 10
        }
        val manager = world.manager()

        // HostsController.restart: start with the pairing link's route, then select the host.
        try {
            manager.start(hostId, LAN.url)
            manager.selectHost(hostId)
            world.settle(500)

            assertEquals(1, world.sessionsMade)
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun anUnreachableLanFallsBackToTheTunnelAfterTheFallbackDelay() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.reach(LAN, target = null)
        val manager = world.manager()

        manager.start(hostId)
        world.settle(1_000)

        world.connected(manager)
        assertEquals(TUNNEL.url, world.state(manager).route?.url)
        assertEquals(TUNNEL.url, world.directory.hint(hostId, "net-1"))
        manager.close()
        world.settle()
    }

    @Test
    fun plainHttpLanIsSkippedByDefaultAndTheTunnelWins() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager(allowCleartext = MutableStateFlow(false))

        manager.start(hostId)
        world.settle(1_000)

        world.connected(manager)
        assertEquals(TUNNEL.url, world.state(manager).route?.url)
        assertFalse(world.net.opened.contains(SessionWorld.socketUrl(LAN)), "no socket opened to the cleartext route")
        manager.close()
        world.settle()
    }

    @Test
    fun anHttpRouteIsSkippedWhileTheSettingIsOffAndRacedOnceItIsOn() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val cleartext = MutableStateFlow(false)
        val manager = world.manager(allowCleartext = cleartext)
        try {
            manager.start(hostId)
            world.settle(1_000)

            world.connected(manager)
            assertEquals(TUNNEL.url, world.state(manager).route?.url)
            assertFalse(world.net.opened.contains(SessionWorld.socketUrl(LAN)), "off: no socket to the cleartext route")

            cleartext.value = true
            world.settle(5_000)

            assertTrue(world.net.opened.contains(SessionWorld.socketUrl(LAN)), "on: the cleartext route is raced")
            world.connected(manager)
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun turningTheSettingOffMovesALiveSessionOffItsHttpRoute() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val cleartext = MutableStateFlow(true)
        val manager = world.manager(allowCleartext = cleartext)
        try {
            manager.start(hostId)
            world.settle(1_000)
            world.connected(manager)
            assertEquals(LAN.url, world.state(manager).route?.url)

            cleartext.value = false
            world.settle(5_000)

            world.connected(manager)
            assertEquals(TUNNEL.url, world.state(manager).route?.url)
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun aTransientDropReportsReconnectingThenConnectedWithoutUserAction() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        val seen = world.record(manager)
        manager.start(hostId)
        world.settle(5_000)
        world.connected(manager)
        val before = seen.size

        world.host.sessionConn().close(1001, "going away")
        world.settle(3_000)

        val afterDrop = seen.drop(before)
        assertEquals(HostStatus.Reconnecting(1, DisconnectReason.Closed(1001, "going away")), afterDrop.first())
        assertTrue(afterDrop.last() is HostStatus.Connected, "ends connected, got $afterDrop")
        assertFalse(seen.any { it.needsUserAction })
        assertEquals(LAN.url, world.state(manager).route?.url)
        manager.close()
        world.settle()
    }

    @Test
    fun aNetworkChangeReRacesAndMovesOffADeadRoute() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        manager.start(hostId)
        world.settle(500)
        assertEquals(LAN.url, world.state(manager).route?.url)

        // Off the home Wi-Fi: the LAN address is gone and its socket with it.
        world.reach(LAN, target = null)
        world.network.network.value = "net-2"
        world.host.sessionConn().close(1001)
        world.settle(3_000)

        world.connected(manager)
        assertEquals(TUNNEL.url, world.state(manager).route?.url)
        assertEquals(TUNNEL.url, world.directory.hint(hostId, "net-2"))
        assertEquals(LAN.url, world.directory.hint(hostId, "net-1"))
        manager.close()
        world.settle()
    }

    @Test
    fun theFirstWordAboutTheNetworkIsNoChangeOfIt() = runTest {
        val world = SessionWorld(this).apply {
            standardHost()
            network.network.value = NETWORK_UNKNOWN
        }
        val manager = world.manager()
        try {
            manager.start(hostId)
            world.settle(1_000)
            world.connected(manager)
            assertEquals(null, world.directory.hint(hostId, NETWORK_UNKNOWN))
            val before = world.net.opened.size

            world.network.network.value = "net-1"
            world.settle(3_000)
            assertEquals(before, world.net.opened.size, "the connection stays as it is")

            world.network.network.value = "net-2"
            world.settle(3_000)
            assertTrue(world.net.opened.size > before, "another network looks for a route")
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun aNetworkAfterNoneIsAChangeThoughNoneWasTheFirstWord() = runTest {
        val world = SessionWorld(this).apply {
            standardHost()
            network.network.value = NETWORK_UNKNOWN
        }
        val manager = world.manager()
        try {
            manager.start(hostId)
            world.settle(1_000)
            world.network.network.value = null
            world.settle(3_000)
            val before = world.net.opened.size

            world.network.network.value = "net-1"
            world.settle(3_000)
            assertTrue(world.net.opened.size > before)
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun aStartWaitsAMomentForTheNetworkAndTakesItsLastRoute() = runTest {
        val world = SessionWorld(this).apply {
            standardHost()
            saveHost(LAN, TUNNEL, hints = mapOf("net-1" to TUNNEL.url))
            network.network.value = NETWORK_UNKNOWN
        }
        val manager = world.manager()
        try {
            manager.start(hostId)
            world.settle(50)
            assertTrue(world.net.opened.isEmpty())

            world.network.network.value = "net-1"
            world.settle(500)
            assertEquals(SessionWorld.socketUrl(TUNNEL), world.net.opened.first())
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun aHealthyDirectRouteReplacesTheTunnelOnlyAfterTheStandbyWindow() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.reach(LAN, target = null)
        val manager = world.manager()
        manager.start(hostId)
        world.settle(1_000)
        assertEquals(TUNNEL.url, world.state(manager).route?.url)

        // Back home: the LAN answers again on a new network.
        world.reach(LAN)
        world.network.network.value = "net-2"
        world.settle(5_000)
        assertEquals(TUNNEL.url, world.state(manager).route?.url, "still on the tunnel inside the standby window")

        world.settle(7_000)
        world.connected(manager)
        assertEquals(LAN.url, world.state(manager).route?.url)
        assertEquals(LAN.url, world.directory.hint(hostId, "net-2"))
        manager.close()
        world.settle()
    }

    @Test
    fun backgroundAndForegroundSendLifecycleFrames() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        manager.start(hostId)
        world.settle(500)
        val conn = world.host.sessionConn()

        world.foreground.foreground.value = false
        world.settle(100)
        assertEquals(listOf("background"), conn.lifecycle.toList())

        world.foreground.foreground.value = true
        world.settle(100)
        assertEquals(listOf("background", "foreground"), conn.lifecycle.toList())
        world.connected(manager)
        manager.close()
        world.settle()
    }

    @Test
    fun aRevokedDeviceNeedsPairingAndTrustIsClearedOnce() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.host.refuseAuth = "AUTH_REVOKED"
        val manager = world.manager()
        val seen = world.record(manager)

        manager.start(hostId)
        world.settle(2_000)

        val status = world.state(manager).status
        assertEquals(HostStatus.NeedsPairing(RefusalReason.Revoked("AUTH_REVOKED")), status)
        assertTrue(status.needsUserAction)
        // Probes never clear trust; the session socket does, once.
        assertEquals(listOf<RefusalReason>(RefusalReason.Revoked("AUTH_REVOKED")), world.credentials.cleared.toList())
        assertEquals(1, seen.count { it.needsUserAction })
        manager.close()
        world.settle()
    }

    @Test
    fun aRevokeCloseOnALiveSessionNeedsPairingAndDropsTheJournal() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        manager.start(hostId)
        world.settle(500)
        backgroundScope.launch { manager.sendPrompt(hostId, prompt("turn-9")) }
        world.settle(100)
        assertEquals(1, world.store.commands.size)

        world.host.sessionConn().close(4001, "revoked")
        world.settle(500)

        assertEquals(HostStatus.NeedsPairing(RefusalReason.Revoked("4001")), world.state(manager).status)
        assertTrue(world.store.commands.isEmpty())
        manager.close()
        world.settle()
    }

    @Test
    fun aPromptSentJustBeforeTheProcessDiedIsResentOnceWithTheSameId() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val first = world.manager()
        first.start(hostId)
        world.settle(500)
        backgroundScope.async { first.sendPrompt(hostId, prompt("turn-1")) }
        world.settle(100)
        assertEquals(listOf("turn-1"), world.host.requests("send_prompt").map { it.commandId?.value })
        assertEquals(listOf("turn-1"), world.store.commands.values.map { it.commandId })

        // The process dies with the turn unanswered; the next process starts from the same disk.
        first.close()
        world.settle(100)
        val connectionsBefore = world.host.connections.size
        world.host.handlers["send_prompt"] = { c, r -> c.ok(r.id, "\"end_turn\"") }
        val second = world.manager()
        val settled = synchronizedList(mutableListOf<CommandSettled>())
        backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { second.settledCommands.collect { settled += it } }

        second.start(hostId)
        world.settle(1_000)

        val resent = world.host.connections.drop(connectionsBefore)
            .flatMap { it.requests.toList() }
            .filter { it.type.value == "send_prompt" }
        assertEquals(1, resent.size)
        assertEquals("turn-1", resent.single().commandId?.value)
        assertEquals("turn-1", resent.single().payload.jsonObject["turnId"]?.jsonPrimitive?.content)
        assertTrue(world.store.commands.isEmpty(), "the answered command leaves the journal")
        assertEquals(listOf("turn-1"), settled.map { it.commandId.value })
        second.close()
        world.settle()
    }

    @Test
    fun aMessageThatTheNextStartSendsAgainIsOnItsWay() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.host.handlers["steer_prompt"] = { _, _ -> }
        val first = world.manager()
        first.start(hostId)
        world.settle(500)
        val steer = SteerPromptPayload(AgentId(FakeHost.AGENT), SessionId("chat-1"), text = "use the old API", steerId = "s1")
        backgroundScope.launch { first.command(hostId, WsMethods.SteerPrompt, steer, CommandId("cmd-1")) }
        world.settle(100)
        first.close()
        world.settle(100)

        val second = world.manager()
        second.start(hostId)
        world.settle(1_000)
        assertFalse(second.drop(hostId, "s1"), "nobody else may take it for lost")
        assertTrue(second.drop(hostId, "s2"))
        assertEquals(1, world.store.commands.size)
        second.close()
        world.settle()
    }

    @Test
    fun aMessageGoesOutOnAFullDisk() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.host.handlers["send_prompt"] = { c, r -> c.ok(r.id, "\"end_turn\"") }
        val manager = world.manager()
        manager.start(hostId)
        world.settle(500)
        world.store.full = true
        val answer = backgroundScope.async { runCatching { manager.sendPrompt(hostId, prompt("turn-1")) } }
        world.settle(500)
        assertEquals(listOf("turn-1"), world.host.requests("send_prompt").map { it.commandId?.value })
        assertTrue(answer.await().getOrNull() is WsResult.Ok)
        manager.close()
        world.settle()
    }

    @Test
    fun aMessageCountsAsSentWhileNobodyCanReadTheJournal() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        try {
            world.store.damaged = true
            assertFalse(manager.drop(hostId, "turn-1"))
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun aMessageNobodySendsIsNotSentAtTheNextStartOnceItWasDropped() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.host.handlers["send_prompt"] = { _, _ -> }
        val first = world.manager()
        try {
            first.start(hostId)
            world.settle(500)
            val answer = backgroundScope.async { first.sendPrompt(hostId, prompt("turn-1")) }
            world.settle(100)
            assertFalse(first.drop(hostId, "turn-1"), "it is on its way")
            first.stop(hostId)
            world.settle(100)
            assertEquals(WsResult.Failed(RequestFailure.NotConnected), answer.await())
            assertEquals(1, world.store.commands.size, "the next start would send it")

            assertTrue(first.drop(hostId, "turn-1"))
            assertTrue(world.store.commands.isEmpty())
        } finally {
            first.close()
            world.settle(100)
        }
        val second = world.manager()
        try {
            second.start(hostId)
            world.settle(1_000)
            assertEquals(1, world.host.requests("send_prompt").size)
        } finally {
            second.close()
            world.settle()
        }
    }

    @Test
    fun aCommandWithAConnectorsSecretsNeverReachesTheDiskJournal() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.host.handlers["create_session"] = { _, _ -> }
        val manager = world.manager()
        manager.start(hostId)
        world.settle(500)
        val server = buildJsonObject {
            put("type", "stdio")
            put("name", "Files")
            put("command", "npx")
        }
        val plain = CreateSessionPayload(AgentId(FakeHost.AGENT))
        backgroundScope.launch { manager.command(hostId, WsMethods.CreateSession, plain, CommandId("plain")) }
        backgroundScope.launch { manager.command(hostId, WsMethods.CreateSession, plain.copy(mcpServers = listOf(server)), CommandId("secret")) }
        world.settle(100)

        assertEquals(setOf("plain", "secret"), world.host.requests("create_session").mapNotNull { it.commandId?.value }.toSet())
        assertEquals(listOf("plain"), world.store.commands.values.map { it.commandId })
        manager.close()
        world.settle()
    }

    @Test
    fun aChatCursorIsPersistedAndResumedAfterARestart() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        (1L..3L).forEach { world.host.logs.getOrPut("sess-1") { mutableListOf() } += it to FakeHost.chunk("sess-1", it) }
        val first = world.manager()
        first.start(hostId)
        world.settle(500)

        val chat = first.subscribe(hostId, SessionId("sess-1"))
        world.settle(2_000)
        assertEquals(StoredCursor(hostId, "sess-1", world.host.logEpoch, 3), world.store.cursors[hostId to "sess-1"])
        chat.close()
        first.close()
        world.settle(100)

        world.host.logs.getValue("sess-1") += 4L to FakeHost.chunk("sess-1", 4)
        val second = world.manager()
        second.start(hostId)
        world.settle(500)
        val connectionsBefore = world.host.connections.size
        val resumed = second.subscribe(hostId, SessionId("sess-1"))
        world.settle(2_000)

        val subscribe = world.host.connections.drop(connectionsBefore - 1)
            .flatMap { it.requests.toList() }
            .last { it.type.value == "subscribe" }
        assertEquals(3L, (subscribe.payload.jsonObject["lastSeq"] as JsonPrimitive).longOrNull)
        assertEquals(world.host.logEpoch, subscribe.payload.jsonObject["logEpoch"]?.jsonPrimitive?.content)
        assertEquals(4L, resumed.cursor.value.lastSeq)
        assertEquals(4L, world.store.cursors[hostId to "sess-1"]?.lastSeq)
        resumed.close()
        second.close()
        world.settle()
    }

    @Test
    fun theChatsOnScreenAreResubscribedFirstAfterAReconnect() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        manager.start(hostId)
        world.settle(500)
        listOf("sess-1", "sess-2", "sess-3").forEach { manager.subscribe(hostId, SessionId(it)) }
        world.settle(500)
        manager.setVisibleChats(hostId, listOf(SessionId("sess-3")))
        world.settle(100)
        val connectionsBefore = world.host.connections.size

        world.host.sessionConn().close(1001)
        world.settle(3_000)

        val order = world.host.connections.drop(connectionsBefore)
            .map { conn -> conn.requests.toList().filter { it.type.value == "subscribe" } }
            .single { it.isNotEmpty() }
            .map { it.payload.jsonObject["sessionId"]?.jsonPrimitive?.content }
        assertEquals(listOf("sess-3", "sess-1", "sess-2"), order)
        manager.close()
        world.settle()
    }

    @Test
    fun anUnreachableHostKeepsRetryingWithoutAskingTheUser() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.reach(LAN, target = null)
        world.reach(TUNNEL, target = null)
        val manager = world.manager()
        val seen = world.record(manager)

        manager.start(hostId)
        world.settle(20_000)
        assertTrue(world.state(manager).status is HostStatus.Reconnecting)

        world.reach(TUNNEL)
        world.settle(40_000)

        world.connected(manager)
        assertFalse(seen.any { it.needsUserAction })
        manager.close()
        world.settle()
    }

    @Test
    fun aConnectionOpenedForAnErrandEndsButNeverTheOneOnScreen() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        val manager = world.manager()
        manager.start(hostId)
        world.settle(500)
        world.connected(manager)

        manager.release(hostId)
        world.settle()
        assertEquals(null, manager.states.value[hostId])

        manager.selectHost(hostId)
        world.settle(500)
        manager.release(hostId)
        world.settle()
        world.connected(manager)
        manager.close()
        world.settle()
    }

    @Test
    fun anErrandThatEndsWhileItsConnectionStartsLeavesNothingOpen() = runTest {
        val world = SessionWorld(this).apply { standardHost() }
        world.directory.readDelayMs = 1_000
        val manager = world.manager()
        manager.start(hostId)
        world.settle(100)
        backgroundScope.launch { manager.release(hostId) }
        world.settle(5_000)
        val left = manager.states.value[hostId]
        manager.close()
        world.settle()
        assertEquals(null, left)
    }

    private fun prompt(turn: String) =
        SendPromptPayload(AgentId(FakeHost.AGENT), SessionId("sess-1"), text = "run the tests", turnId = TurnId(turn))
}
