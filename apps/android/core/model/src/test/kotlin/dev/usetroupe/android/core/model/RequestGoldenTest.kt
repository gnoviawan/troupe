package dev.usetroupe.android.core.model

import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Each v1 request fixture decodes into its typed payload and encodes back to the same keys. */
class RequestGoldenTest {
    private fun request(label: String): WsRequest = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, label))

    @Suppress("UNCHECKED_CAST")
    private fun roundTrip(label: String, method: WsMethod<*, *>): Any? {
        val typed = method as WsMethod<Any?, Any?>
        val request = request(label)
        assertEquals("ws-request $label type", typed.type, request.type)
        val payload = typed.decodePayload(request)
        val rebuilt = typed.request(request.id, payload, request.commandId)
        assertSamePayload("ws-request $label", request.payload, rebuilt.payload)
        assertEquals("ws-request $label command_id", request.commandId, rebuilt.commandId)
        return payload
    }

    @Test
    fun everyV1RequestRoundTrips() {
        for ((label, method) in V1.requests) roundTrip(label, method)
    }

    @Test
    fun authenticateCarriesTheLegacyTokenShape() {
        val auth = roundTrip("authenticate", WsMethods.Authenticate) as AcpAuthenticatePayload
        assertEquals(WS_PROTOCOL_VERSION, auth.protocolVersion)
        assertEquals(DeviceId("fixture-device"), auth.deviceId)
        assertEquals("fixture-tab", auth.clientInstanceId)
        assertEquals("fixture-token", auth.token)
        assertTrue("toString redacts the token", "fixture-token" !in auth.toString())
    }

    @Test
    fun deviceAuthenticateWritesBothVersions() {
        val request = WsMethods.AuthenticateDevice.request(
            id = "a1",
            payload = DeviceAuthenticatePayload(
                clientInstanceId = "tab",
                deviceId = DeviceId("dev-1"),
                credential = "secret",
                publicSpki = "spki",
                signature = "sig",
                platform = "android",
            ),
        )
        val payload = request.payload.jsonObject
        assertEquals(JsonPrimitive(WS_PROTOCOL_VERSION), payload["protocolVersion"])
        assertEquals(JsonPrimitive(DEVICE_AUTH_VERSION), payload["version"])
        assertEquals(JsonPrimitive("secret"), payload["credential"])
        assertNull(payload["pairingCode"])
        assertEquals(WsRequestType.Authenticate, request.type)
        assertTrue(
            "toString redacts the credential",
            "secret" !in WsMethods.AuthenticateDevice.decodePayload(request).toString(),
        )
    }

    @Test
    fun watchAndUnwatchNameTheirScope() {
        val watch = roundTrip("watch", WsMethods.Watch) as WatchPayload
        assertEquals(WsWatchName.Projects, watch.watch)
        assertEquals("", watch.scope)
        val unwatch = roundTrip("unwatch", WsMethods.Unwatch) as WatchPayload
        assertEquals(WsWatchName.Store, unwatch.watch)
        assertEquals("device/fixture-device/fixture/key", unwatch.scope)
    }

    @Test
    fun spawnAgentCarriesTheSixConfigFields() {
        val spawn = roundTrip("spawn_agent", WsMethods.SpawnAgent) as SpawnAgentPayload
        assertEquals("fake-longrun", spawn.config.configId)
        assertEquals("Fake Longrun", spawn.config.name)
        assertEquals("bun", spawn.config.command)
        assertEquals(listOf("/fixture/repo/tests/e2e/fake-longrun-agent.ts"), spawn.config.args)
        assertEquals(mapOf("RATE" to "5"), spawn.config.env)
        assertEquals(false, spawn.config.allowTerminal)
        assertEquals(ProjectId("fixture-proj-a"), spawn.projectId)
        assertNull(spawn.sessionId)
        assertEquals(CommandId("fixture-spawn"), request("spawn_agent").commandId)
    }

    @Test
    fun createSessionAlwaysWritesMcpServersAndEphemeral() {
        val create = roundTrip("create_session", WsMethods.CreateSession) as CreateSessionPayload
        assertEquals(AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"), create.agentId)
        assertEquals("/fixture/work/proj-a", create.cwd)
        assertEquals(ProjectId("fixture-proj-a"), create.projectId)
        assertEquals(emptyList<Any>(), create.mcpServers)
        val minimal = WsMethods.CreateSession.request("c1", CreateSessionPayload(AgentId("a"), cwd = "/w")).payload.jsonObject
        assertEquals(setOf("agentId", "cwd", "mcpServers", "ephemeral"), minimal.keys)
    }

    @Test
    fun reopenRequestsNameAgentSessionAndCwd() {
        for ((label, method) in listOf("load_session" to WsMethods.LoadSession, "resume_session" to WsMethods.ResumeSession)) {
            val reopen = roundTrip(label, method) as SessionReopenPayload
            assertEquals(SessionId("sess-b9ac9edb"), reopen.sessionId)
            assertEquals("/fixture/work/proj-a", reopen.cwd)
            assertNull("$label without mcpServers reopens without a client MCP list", reopen.mcpServers)
        }
    }

    @Test
    fun subscribeAndOpenPersistedSessionCarryTheCursor() {
        val live = roundTrip("subscribe", WsMethods.Subscribe) as SubscribePayload
        assertEquals(SessionId("sess-b9ac9edb"), live.sessionId)
        assertNull(live.lastSeq)
        val open = roundTrip("open_persisted_session", WsMethods.OpenPersistedSession) as SubscribePayload
        assertEquals(0L, open.lastSeq)
    }

    @Test
    fun historyPagesCarryTheirBounds() {
        val tail = roundTrip("get_session_payload_tail", WsMethods.GetSessionPayloadTail) as SessionPayloadTailRequest
        assertEquals(2, tail.limit)
        val before = roundTrip("get_session_payload_before", WsMethods.GetSessionPayloadBefore) as SessionPayloadBeforeRequest
        assertEquals(62L, before.beforeSeq)
        assertEquals(2, before.limit)
    }

    @Test
    fun sendPromptTurnIdEqualsCommandId() {
        val send = roundTrip("send_prompt", WsMethods.SendPrompt) as SendPromptPayload
        assertEquals(TurnId("fixture-turn-1"), send.turnId)
        assertEquals(request("send_prompt").commandId?.value, send.turnId?.value)
        assertEquals("[DOCK] [USAGE] [ASK:permission] [DURATION:3] record fixtures", send.text)
        assertNull(send.content)
    }

    @Test
    fun permissionAnswerNamesTheOption() {
        val answer = roundTrip("respond_permission", WsMethods.RespondPermission) as RespondPermissionPayload
        assertEquals("perm-e3d0cb63-aea4-4e90-bedb-e8bd71d48dc7", answer.requestId)
        assertEquals("reject-once", answer.optionId)
        val deny = WsMethods.RespondPermission.request("r", RespondPermissionPayload(requestId = "perm-1")).payload.jsonObject
        assertEquals("a deny omits optionId", setOf("requestId"), deny.keys)
    }

    @Test
    fun sessionControlsNameTheirTargets() {
        assertEquals("opus-5-5", (roundTrip("set_model", WsMethods.SetModel) as SetModelPayload).modelId)
        assertEquals("plan", (roundTrip("set_mode", WsMethods.SetMode) as SetModePayload).modeId)
        val option = roundTrip("set_config_option", WsMethods.SetConfigOption) as SetConfigOptionPayload
        assertEquals("thought_level", option.configId)
        assertEquals(JsonPrimitive("high"), option.valueId)
    }

    @Test
    fun markChatReadCarriesTheTurnEnd() {
        val mark = roundTrip("mark_chat_read", WsMethods.MarkChatRead) as ChatReadMark
        assertEquals(62L, mark.seq)
        assertEquals("e07754a6-7529-42cf-9d37-1f82a4298cc2", mark.logEpoch)
    }

    @Test
    fun storeReadNamesItsKey() {
        assertEquals("device/fixture-device/fixture/key", (roundTrip("store_read", WsMethods.StoreRead) as StoreReadPayload).key)
    }
}

/** The v1 fixture labels and the methods that type them. */
object V1 {
    val requests: List<Pair<String, WsMethod<*, *>>> = listOf(
        "authenticate" to WsMethods.Authenticate,
        "get_auth_status" to WsMethods.GetAuthStatus,
        "ping" to WsMethods.Ping,
        "watch" to WsMethods.Watch,
        "unwatch" to WsMethods.Unwatch,
        "list_persisted_sessions" to WsMethods.ListPersistedSessions,
        "mark_chat_read" to WsMethods.MarkChatRead,
        "list_agents" to WsMethods.ListAgents,
        "subscribe" to WsMethods.Subscribe,
        "open_persisted_session" to WsMethods.OpenPersistedSession,
        "recover_session_snapshot" to WsMethods.RecoverSessionSnapshot,
        "get_session_cursor" to WsMethods.GetSessionCursor,
        "get_session_payload" to WsMethods.GetSessionPayload,
        "get_session_payload_tail" to WsMethods.GetSessionPayloadTail,
        "get_session_payload_before" to WsMethods.GetSessionPayloadBefore,
        "send_prompt" to WsMethods.SendPrompt,
        "cancel_prompt" to WsMethods.CancelPrompt,
        "stop_subagent" to WsMethods.StopSubagent,
        "respond_permission" to WsMethods.RespondPermission,
        "store_read" to WsMethods.StoreRead,
        "list_acp_catalog" to WsMethods.ListAcpCatalog,
        "get_acp_agent_overlay" to WsMethods.GetAcpAgentOverlay,
        "spawn_agent" to WsMethods.SpawnAgent,
        "create_session" to WsMethods.CreateSession,
        "load_session" to WsMethods.LoadSession,
        "resume_session" to WsMethods.ResumeSession,
        "set_model" to WsMethods.SetModel,
        "set_mode" to WsMethods.SetMode,
        "set_config_option" to WsMethods.SetConfigOption,
    )

    /** Second replies to a v1 request, labelled `<request>.<case>`. */
    val replyCases: List<Pair<String, WsMethod<*, *>>> = listOf(
        "authenticate.device" to WsMethods.AuthenticateDevice,
        "authenticate.routes" to WsMethods.AuthenticateDevice,
        "list_persisted_sessions.quick_chat" to WsMethods.ListPersistedSessions,
    )

    /** ws-event labels this model types; every other label must decode to [SessionEvent.Unknown]. */
    val events: Map<String, Class<out SessionEvent>> = mapOf(
        "auth_required" to SessionEvent.AuthRequired::class.java,
        "authChallenge" to SessionEvent.AuthChallengeReceived::class.java,
        "session_created" to SessionEvent.SessionCreated::class.java,
        "user_prompt" to SessionEvent.UserPrompt::class.java,
        "message_chunk" to SessionEvent.MessageChunk::class.java,
        "tool_call" to SessionEvent.ToolCallStarted::class.java,
        "tool_call_update" to SessionEvent.ToolCallUpdated::class.java,
        "plan_update" to SessionEvent.PlanUpdated::class.java,
        "prompt_complete" to SessionEvent.PromptCompleted::class.java,
        "session_info_update" to SessionEvent.SessionInfoUpdated::class.java,
        "local_title_generated" to SessionEvent.LocalTitleGenerated::class.java,
        "agent_working" to SessionEvent.AgentWorking::class.java,
        "agent_error" to SessionEvent.AgentError::class.java,
        "permission_request" to SessionEvent.PermissionRequested::class.java,
        "permission_resolved" to SessionEvent.PermissionResolved::class.java,
        "models_update" to SessionEvent.ModelsUpdated::class.java,
        "mode_update" to SessionEvent.ModeUpdated::class.java,
        "config_options_update" to SessionEvent.ConfigOptionsUpdated::class.java,
    )

    /** ws-watch labels this model types. */
    val watches: List<String> = listOf(
        "projects.state",
        "projects.delta",
        "chat_history.state",
        "chat_history.delta",
        "chat_activity.state",
        "chat_activity.delta",
        "agents.state",
        "agents.delta.agent_spawned",
        "agents.delta.agent_disconnected",
        "store.state",
        "store.delta",
    )
}
