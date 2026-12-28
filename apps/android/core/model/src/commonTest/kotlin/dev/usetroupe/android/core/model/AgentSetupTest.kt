package dev.usetroupe.android.core.model

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.serialization.json.Json

/** Installing and signing in an agent, and the subagent settings, against the recorded frames. */
class AgentSetupTest {
    @Test
    fun `every request has the host's name and payload`() {
        roundTrip(AgentSetupMethods.Install)
        roundTrip(AgentSetupMethods.Authenticate)
        roundTrip(AgentSetupMethods.DeliverRedirect)
        roundTrip(SubagentSettingsMethods.Get)
        roundTrip(SubagentSettingsMethods.Set)
    }

    @Test
    fun `a change names only what changes`() {
        val request = SubagentSettingsMethods.Set.request("r", SubagentSettingsChange(maxDepth = 3))
        assertEquals("""{"maxDepth":3}""", request.payload.toString())
    }

    @Test
    fun `the subagent settings of a host`() {
        val settings = reply(SubagentSettingsMethods.Get)
        assertEquals(Triple(true, 4, 2), Triple(settings.enabled, settings.maxRunning, settings.maxDepth))
        val profile = settings.profiles.single()
        assertEquals("Fake Longrun", profile.agentName)
        assertTrue(profile.implicit)
        assertTrue(profile.asksFirst)
        assertEquals(2, reply(SubagentSettingsMethods.Set).maxRunning)
    }

    @Test
    fun `only a sign-in that runs in a browser works from a phone`() {
        val outcome = TroupeJson.decodeFromString(
            SpawnOutcome.serializer(),
            """{"agentId":"a","capabilities":{},"hostAuthReady":false,"authMethods":[
                {"id":"chat-gpt-device-code","name":"Use a device code","type":"agent"},
                {"id":"login","name":"Log in","type":"terminal","args":["login"],"env":{}},
                {"id":"key","name":"API key","type":"env_var"},
                {"id":"typed-key","name":"Type a key","type":"agent","takesApiKey":true},
                "not a method"]}""",
        )
        assertEquals(
            listOf("chat-gpt-device-code" to true, "login" to false, "key" to false, "typed-key" to false),
            outcome.signInMethods.map { it.id to it.worksFromHere },
        )
    }

    @Test
    fun `what a signing-in agent asks for`() {
        val page = notice("browser_open_request", """{"agentId":"a","url":"https://login.invalid/start?state=s3cret"}""")
        assertEquals(AgentSignInNotice.OpenPage(AgentId("a"), "https://login.invalid/start?state=s3cret"), page)
        val code = assertIs<AgentSignInNotice.EnterCode>(
            notice("agent_sign_in_request", """{"agentId":"a","requestId":"q1","url":"https://login.invalid/device","message":"Enter this code: ABCD-1234"}"""),
        )
        assertEquals("q1", code.requestId)
        assertEquals(AgentSignInNotice.Settled(AgentId("a"), "q1"), notice("agent_sign_in_resolved", """{"agentId":"a","requestId":"q1"}"""))
        assertNull(notice("agent_spawned", """{"agentId":"a"}"""))
        assertNull(notice("browser_open_request", "{}"))
    }

    @Test
    fun `no link or code reaches a log line`() {
        val shown = listOf(
            AgentSignInNotice.OpenPage(AgentId("a"), "https://login.invalid/?state=s3cret"),
            AgentSignInNotice.EnterCode(AgentId("a"), "q1", "https://login.invalid/?state=s3cret", "Code: s3cret"),
            DeliverRedirectPayload(AgentId("a"), "http://localhost:1455/?code=s3cret"),
            AgentsDelta(AgentsWatchEvent("browser_open_request"), Json.parseToJsonElement("""{"url":"https://login.invalid/?state=s3cret"}""")),
        )
        for (value in shown) assertFalse("s3cret" in value.toString(), value::class.simpleName)
        assertTrue(DeliverRedirectPayload(AgentId("a"), "x").holdsSecrets)
    }

    @Test
    fun `the listener's answer counts from 200 to 399`() {
        assertEquals(listOf(false, true, true, false), listOf(199, 200, 302, 400).map { DeliveredRedirect(it).accepted })
    }

    private fun notice(event: String, payload: String) = AgentSignInNotice.of(AgentsDelta(AgentsWatchEvent(event), Json.parseToJsonElement(payload)))

    private fun <P, R> roundTrip(method: WsMethod<P, R>) {
        val label = method.type.value
        val recorded = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, label))
        assertEquals(label, recorded.type.value)
        assertSamePayload(label, recorded.payload, method.request(recorded.id, method.decodePayload(recorded)).payload)
    }

    private fun <P, R> reply(method: WsMethod<P, R>): R =
        method.decodeReply(WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, method.type.value).toString()) as WsReply.Ok)
}
