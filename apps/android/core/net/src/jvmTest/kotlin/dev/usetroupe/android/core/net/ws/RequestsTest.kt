package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.AgentSetupMethods
import dev.usetroupe.android.core.model.AuthenticateAgentPayload
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.InstallAgentPayload
import dev.usetroupe.android.core.model.InstalledAgent
import dev.usetroupe.android.core.model.PromptReceipt
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Request/reply correlation, the command journal and watches (protocol.md §1.3, §3.2, §4.4). */
@OptIn(ExperimentalCoroutinesApi::class)
class RequestsTest {
    private val sid = SessionId("sess-b9ac9edb")
    private val agent = AgentId(FakeHost.AGENT)

    private fun prompt(turn: String) = SendPromptPayload(agent, sid, text = "fix the test", turnId = TurnId(turn))

    @Test
    fun a_request_is_answered_by_its_id_and_unknown_ids_are_ignored() = runTest {
        val host = FakeHost()
        host.handlers["ping"] = { c, r ->
            c.ok("not-a-request", "{}")
            c.ok(r.id, "{}")
        }
        val h = Harness(this, host).start()
        val result = async { h.connection.request(WsMethods.Ping, Empty) }
        h.settle()
        assertEquals(WsResult.Ok(Empty), result.await())
        h.connected()
        h.finish()
    }

    @Test
    fun error_replies_and_timeouts_are_typed() = runTest {
        val host = FakeHost()
        host.handlers["cancel_prompt"] = { c, r -> c.err(r.id, "forbidden", "view-only device") }
        host.handlers["list_agents"] = { _, _ -> }
        val h = Harness(this, host).start()
        val refused = async { h.connection.request(WsMethods.CancelPrompt, AgentSessionPayload(agent, sid)) }
        val silent = async { h.connection.request(WsMethods.ListAgents, Empty, timeoutMs = 3_000) }
        h.settle()
        assertEquals(WsErrorCode.Forbidden, (refused.await() as WsResult.Err).error.code)
        h.settle(3_000)
        assertEquals(WsResult.Failed(RequestFailure.Timeout), silent.await())
        h.finish()
    }

    @Test
    fun a_request_made_before_connect_waits_for_it() = runTest {
        val h = Harness(this)
        val result = async { h.connection.request(WsMethods.Ping, Empty) }
        h.settle()
        assertFalse(result.isCompleted)
        h.start()
        assertEquals(WsResult.Ok(Empty), result.await())
        h.finish()
    }

    @Test
    fun a_refused_connection_fails_requests_at_once() = runTest {
        val host = FakeHost().apply { refuseAuth = "AUTH_REVOKED" }
        val h = Harness(this, host).start()
        val result = async { h.connection.request(WsMethods.Ping, Empty) }
        h.settle()
        assertEquals(WsResult.Failed(RequestFailure.NotConnected), result.await())
        h.finish()
    }

    @Test
    fun send_prompt_uses_the_turn_id_as_command_id_and_resends_it_after_a_reconnect() = runTest {
        val host = FakeHost()
        var sends = 0
        host.handlers["send_prompt"] = { c, r ->
            sends++
            // First socket: accepted, then the socket dies before the turn ends. Second: a receipt.
            if (sends == 1) c.close(1001, "going away") else c.ok(r.id, """{"receipt":"in_progress"}""")
        }
        val h = Harness(this, host).start()
        val result = async { h.connection.sendPrompt(prompt("t-7f3c")) }
        h.settle()
        assertEquals(1, sends)
        h.settle(1_000)
        h.connected()
        assertEquals(WsResult.Ok(SendPromptReply.Receipt(PromptReceipt.InProgress)), result.await())

        val requests = host.requests("send_prompt")
        assertEquals(2, requests.size)
        assertEquals(listOf(CommandId("t-7f3c"), CommandId("t-7f3c")), requests.map { it.commandId })
        assertEquals("t-7f3c", requests[1].payload.jsonObject["turnId"]!!.jsonPrimitive.content)
        assertNotEquals("each socket gets a fresh request id", requests[0].id, requests[1].id)
        h.finish()
    }

    @Test
    fun a_prompt_sent_while_offline_goes_out_once_connected() = runTest {
        val host = FakeHost()
        host.handlers["send_prompt"] = { c, r -> c.ok(r.id, "\"end_turn\"") }
        val h = Harness(this, host)
        val result = async { h.connection.sendPrompt(prompt("t-1")) }
        h.settle()
        h.start()
        assertEquals(WsResult.Ok(SendPromptReply.Completed(StopReason("end_turn"))), result.await())
        assertEquals(1, host.requests("send_prompt").size)
        h.finish()
    }

    @Test
    fun an_uncertain_answer_is_resent_with_the_same_id_on_the_ladder() = runTest {
        val host = FakeHost()
        var sends = 0
        host.handlers["respond_permission"] = { c, r ->
            sends++
            if (sends == 1) c.err(r.id, "agent_crashed") else c.ok(r.id, "{}")
        }
        val h = Harness(this, host).start()
        val payload = dev.usetroupe.android.core.model.RespondPermissionPayload(agent, "perm-1", "allow-once")
        val result = async { h.connection.command(WsMethods.RespondPermission, payload, CommandId("c-1")) }
        h.settle()
        assertEquals(1, sends)
        h.settle(1_000)
        assertEquals(WsResult.Ok(Empty), result.await())
        assertEquals(listOf(CommandId("c-1"), CommandId("c-1")), host.requests("respond_permission").map { it.commandId })
        h.finish()
    }

    /** The host answers a resend of a command that still runs with a receipt, not with an error (`ws/commands.rs` `reply_of`). */
    @Test
    fun a_command_that_still_runs_after_a_reconnect_is_asked_about_until_it_is_done() = runTest {
        val host = FakeHost()
        var sends = 0
        host.handlers["install_acp_agent"] = { c, r ->
            when (++sends) {
                1 -> c.close(1001, "going away")
                in 2..7 -> c.ok(r.id, """{"receipt":"in_progress"}""")
                else -> c.ok(r.id, """{"command":"npx"}""")
            }
        }
        val h = Harness(this, host).start()
        val result = async { h.connection.command(AgentSetupMethods.Install, InstallAgentPayload("gemini"), CommandId("c-1")) }
        h.settle(1_000)
        h.connected()
        assertFalse("a receipt is not an answer", result.isCompleted)
        h.settle(30_000)
        assertEquals(WsResult.Ok(InstalledAgent("npx")), result.await())
        assertEquals(List(8) { CommandId("c-1") }, host.requests("install_acp_agent").map { it.commandId })
        h.finish()
    }

    @Test
    fun a_sign_in_waits_for_the_person_also_after_a_dropped_connection() = runTest {
        val host = FakeHost()
        var running = true
        host.handlers["authenticate_agent"] = { c, r -> c.ok(r.id, if (running) """{"receipt":"in_progress"}""" else """{"receipt":"accepted"}""") }
        val h = Harness(this, host).start()
        val result = async { h.connection.command(AgentSetupMethods.Authenticate, AuthenticateAgentPayload(agent, "oauth"), CommandId("c-1")) }
        repeat(90) { h.settle(10_000) }
        assertFalse("a quarter of an hour in the browser", result.isCompleted)
        running = false
        h.settle(10_000)
        assertEquals(WsResult.Ok(Empty), result.await())
        assertEquals(setOf(CommandId("c-1")), host.requests("authenticate_agent").map { it.commandId }.toSet())
        h.finish()
    }

    @Test
    fun outcome_unknown_is_final() = runTest {
        val host = FakeHost()
        host.handlers["send_prompt"] = { c, r -> c.err(r.id, "outcome_unknown") }
        val h = Harness(this, host).start()
        val result = async { h.connection.sendPrompt(prompt("t-2")) }
        h.settle(10_000)
        assertEquals(WsErrorCode.OutcomeUnknown, (result.await() as WsResult.Err).error.code)
        assertEquals(1, host.requests("send_prompt").size)
        h.finish()
    }

    @Test
    fun watch_emits_state_then_in_sequence_deltas_and_resyncs_out_of_sequence() = runTest {
        val host = FakeHost()
        val h = Harness(this, host).start()
        val updates = mutableListOf<WatchUpdate>()
        val job = backgroundScope.launch { h.connection.watch(WsWatchName.Projects).collect { updates += it } }
        h.settle()
        assertEquals(1, host.requests("watch").size)
        assertEquals(1, (updates.single() as WatchUpdate.Projects).list.projects.size)

        h.conn().push(host.watchDelta("projects", 2))
        h.settle()
        assertEquals(2, (updates.last() as WatchUpdate.Projects).list.projects.size)

        // n jumps from 2 to 4: re-send `watch` for fresh state instead of applying it.
        h.conn().push(host.watchDelta("projects", 4))
        h.settle()
        assertEquals(2, host.requests("watch").size)
        assertEquals(3, updates.size)
        assertEquals(1, (updates.last() as WatchUpdate.Projects).list.projects.size)

        // A new hostEpoch (host restart) is also out of sequence.
        h.conn().push(host.watchDelta("projects", 2, epoch = "restarted"))
        h.settle()
        assertEquals(3, host.requests("watch").size)

        // `{"resync": true}` too.
        h.conn().push("""{"type":"watch","watch":"projects","scope":"","revision":{"hostEpoch":"${host.watchEpoch}","n":2},"delta":{"resync":true}}""")
        h.settle()
        assertEquals(4, host.requests("watch").size)

        job.cancel()
        h.settle()
        assertEquals(1, host.requests("unwatch").size)
        h.finish()
    }

    @Test
    fun watches_are_re_sent_after_a_reconnect_with_fresh_state() = runTest {
        val host = FakeHost()
        val h = Harness(this, host).start()
        val updates = mutableListOf<WatchUpdate>()
        backgroundScope.launch { h.connection.watch(WsWatchName.Projects).collect { updates += it } }
        h.settle()
        h.conn().close(1001, "going away")
        h.settle(1_000)
        h.connected()
        assertEquals(2, host.connections.size)
        assertEquals(1, host.connections[1].requests.count { it.type.value == "watch" })
        assertEquals(2, updates.count { it is WatchUpdate.Projects })
        assertTrue(host.connections[1].requests.first().type.value == "authenticate")
        h.finish()
    }
}
