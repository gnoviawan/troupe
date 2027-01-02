package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.crypto.RelayBearer
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The pure rules: route URLs, timers, the cursor verdict and refusal classes. */
class WsRulesTest {
    @Test
    fun direct_route_becomes_the_ws_path_without_query_or_fragment() {
        val target = RouteTargets.resolve(HostRoute.Direct("https://host.example:8443/some/page?token=x#frag"))
        assertEquals(RouteTarget.Socket("wss://host.example:8443/ws", emptyMap(), relay = false), target)
        val wss = RouteTargets.resolve(HostRoute.Direct("wss://host.example/ws"))
        assertEquals("wss://host.example/ws", (wss as RouteTarget.Socket).url)
    }

    @Test
    fun plain_ws_direct_route_is_refused_unless_insecure_lan_is_allowed() {
        assertEquals(
            RouteTarget.Refused(RefusalReason.InsecureRoute),
            RouteTargets.resolve(HostRoute.Direct("ws://192.168.1.20:7681/ws")),
        )
        assertEquals(
            RouteTarget.Refused(RefusalReason.InsecureRoute),
            RouteTargets.resolve(HostRoute.Direct("http://127.0.0.1:7681")),
        )
        val allowed = RouteTargets.resolve(HostRoute.Direct("ws://192.168.1.20:7681/ws", allowInsecureLan = true))
        assertEquals("ws://192.168.1.20:7681/ws", (allowed as RouteTarget.Socket).url)
    }

    @Test
    fun unparseable_route_is_refused() {
        assertTrue(RouteTargets.resolve(HostRoute.Direct("not a url")) is RouteTarget.Refused)
        assertTrue(RouteTargets.resolve(HostRoute.Direct("wss://user:pw@host.example")) is RouteTarget.Refused)
    }

    @Test
    fun relay_route_targets_the_host_channel_with_the_native_bearer_header() {
        val bearer = RelayBearer("tcs_abc", "https://connect.usetroupe.dev")
        val target = RouteTargets.resolve(HostRoute.Relay("host-1", "https://connect.usetroupe.dev", bearer))
        assertEquals(
            RouteTarget.Socket(
                "wss://connect.usetroupe.dev/v1/relay/host-1/ws",
                mapOf("X-Troupe-Connect-Authorization" to "Bearer tcs_abc"),
                relay = true,
            ),
            target,
        )
    }

    @Test
    fun relay_bearer_is_not_sent_to_another_origin_and_anonymous_relay_has_no_header() {
        val foreign = RelayBearer("tcs_abc", "https://evil.example")
        val target = RouteTargets.resolve(HostRoute.Relay("host-1", "https://connect.usetroupe.dev", foreign))
        assertEquals(emptyMap<String, String>(), (target as RouteTarget.Socket).headers)
        val anonymous = RouteTargets.resolve(HostRoute.Relay("host-1", "https://connect.usetroupe.dev", null))
        assertEquals(emptyMap<String, String>(), (anonymous as RouteTarget.Socket).headers)
    }

    @Test
    fun relay_over_http_is_loopback_only() {
        assertEquals(
            RouteTarget.Refused(RefusalReason.InsecureRoute),
            RouteTargets.resolve(HostRoute.Relay("host-1", "http://connect.example")),
        )
        val local = RouteTargets.resolve(HostRoute.Relay("host-1", "http://127.0.0.1:8787/"))
        assertEquals("ws://127.0.0.1:8787/v1/relay/host-1/ws", (local as RouteTarget.Socket).url)
    }

    @Test
    fun backoff_doubles_from_half_a_second_to_eight_with_quarter_jitter() {
        val timing = WsTiming()
        val random = Random(1)
        val expected = listOf(500L, 1_000, 2_000, 4_000, 8_000, 8_000, 8_000)
        expected.forEachIndexed { attempt, base ->
            repeat(50) {
                val delay = timing.backoffMs(attempt, random)
                assertTrue("attempt $attempt delay $delay", delay in (base * 0.75).toLong()..(base * 1.25).toLong())
            }
        }
    }

    @Test
    fun reply_budgets_follow_the_host_bounds() {
        val timing = WsTiming()
        assertNull("send_prompt answers when the turn ends", timing.replyBudgetMs(WsRequestType.SendPrompt))
        assertEquals(10_000L, timing.replyBudgetMs(WsRequestType.Authenticate))
        assertEquals(10_000L, timing.replyBudgetMs(WsRequestType.Watch))
        assertEquals(90_000L, timing.replyBudgetMs(WsRequestType.CreateSession))
        assertEquals(150_000L, timing.replyBudgetMs(WsRequestType.SpawnAgent))
        assertEquals(330_000L, timing.replyBudgetMs(WsRequestType("install_acp_agent")))
        assertNull("the person takes as long as they need", timing.replyBudgetMs(WsRequestType("authenticate_agent")))
        assertEquals(60_000L, timing.replyBudgetMs(WsRequestType.Ping))
    }

    @Test
    fun session_retry_doubles_from_one_to_thirty_seconds() {
        val timing = WsTiming()
        assertEquals(listOf(1_000L, 2_000, 4_000, 8_000, 16_000, 30_000), (1..6).map { timing.sessionRetryMs(it) })
    }

    @Test
    fun cursor_verdict_matches_the_host_contract() {
        val cursor = SessionCursor("epoch", lastSeq = 5, headSeq = 9)
        assertEquals(SessionCursor.Verdict.Duplicate, cursor.judge(5))
        assertEquals(SessionCursor.Verdict.Duplicate, cursor.judge(1))
        assertEquals("replay holes are allowed", SessionCursor.Verdict.Apply, cursor.judge(8))
        assertEquals(SessionCursor.Verdict.Apply, cursor.judge(10))
        assertEquals(SessionCursor.Verdict.Gap, cursor.judge(11))
        val live = SessionCursor("epoch", lastSeq = 12, headSeq = 9)
        assertEquals(SessionCursor.Verdict.Apply, live.judge(13))
        assertEquals(SessionCursor.Verdict.Gap, live.judge(14))
        assertTrue(SessionCursor(null, lastSeq = 3).needsRecovery)
        assertFalse(SessionCursor(null, lastSeq = 0).needsRecovery)
    }

    @Test
    fun refusal_codes_split_into_trust_clearing_terminal_and_retryable() {
        fun classify(code: String) = AuthRefusals.classify(WsError(WsErrorCode(code), "m"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.Revoked("AUTH_REVOKED")), classify("AUTH_REVOKED"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.Revoked("DEVICE_REVOKED")), classify("DEVICE_REVOKED"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.Rejected("AUTH_NOT_APPROVED")), classify("AUTH_NOT_APPROVED"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.RePair("AUTH_WRONG_KEY")), classify("AUTH_WRONG_KEY"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.RePair("AUTH_UNKNOWN_CREDENTIAL")), classify("AUTH_UNKNOWN_CREDENTIAL"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.RePair("PAIRING_EXPIRED")), classify("PAIRING_EXPIRED"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.RemotePolicyOff), classify("REMOTE_POLICY_OFF"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.ProtocolMismatch("m")), classify("protocol_version_mismatch"))
        assertEquals(AuthRefusal.Retry("AUTH_EXPIRED"), classify("AUTH_EXPIRED"))
        assertEquals(AuthRefusal.Retry("AUTH_REPLAY"), classify("AUTH_REPLAY"))
        assertEquals(AuthRefusal.Terminal(RefusalReason.Unauthorized("AUTH_INVALID_SIGNATURE", "m")), classify("AUTH_INVALID_SIGNATURE"))
        assertTrue(RefusalReason.Revoked("x").clearsTrust)
        assertTrue(RefusalReason.RePair("x").clearsTrust)
        assertFalse(RefusalReason.RemotePolicyOff.clearsTrust)
        assertFalse(RefusalReason.HostKeyChanged.clearsTrust)
    }
}
