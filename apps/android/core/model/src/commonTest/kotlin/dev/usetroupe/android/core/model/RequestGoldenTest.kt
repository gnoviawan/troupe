package dev.usetroupe.android.core.model

import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import kotlin.reflect.KClass
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Each v1 request fixture decodes into its typed payload and encodes back to the same keys. */
class RequestGoldenTest {
    private fun request(label: String): WsRequest = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, label))

    @Suppress("UNCHECKED_CAST")
    private fun roundTrip(label: String, method: WsMethod<*, *>): Any? {
        val typed = method as WsMethod<Any?, Any?>
        val request = request(label)
        assertEquals(typed.type, request.type, "ws-request $label type")
        val payload = typed.decodePayload(request)
        val rebuilt = typed.request(request.id, payload, request.commandId)
        assertSamePayload("ws-request $label", request.payload, rebuilt.payload)
        assertEquals(request.commandId, rebuilt.commandId, "ws-request $label command_id")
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
        assertTrue("fixture-token" !in auth.toString(), "toString redacts the token")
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
            "secret" !in WsMethods.AuthenticateDevice.decodePayload(request).toString(),
            "toString redacts the credential",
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
            assertNull(reopen.mcpServers, "$label without mcpServers reopens without a client MCP list")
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
        assertEquals(setOf("requestId"), deny.keys, "a deny omits optionId")
    }

    @Test
    fun questionAnswerCarriesTheValuesAndACancelOmitsThem() {
        val answer = roundTrip("answer_question", WsMethods.AnswerQuestion) as AnswerQuestionPayload
        assertEquals("q-fcb73ba4-6296-4998-b80e-4691d48d5994", answer.questionId)
        assertEquals(AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"), answer.agentId)
        assertEquals(listOf("yes"), answer.values)
        assertEquals(CommandId("fixture-answer"), request("answer_question").commandId, "answer_question is ledgered")
        val cancel = WsMethods.AnswerQuestion.request("q", AnswerQuestionPayload(questionId = "q-1")).payload.jsonObject
        assertEquals(setOf("questionId"), cancel.keys, "a cancel omits values")
    }

    @Test
    fun elicitationAnswerNamesTheActionAndCarriesContentOnlyOnAccept() {
        val cancel = roundTrip("respond_elicitation", WsMethods.RespondElicitation) as RespondElicitationPayload
        assertEquals(AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"), cancel.agentId)
        assertEquals("missing", cancel.requestId)
        assertEquals(ElicitationAction.Cancel, cancel.action)
        assertNull(cancel.content)
        assertEquals(CommandId("fixture-elicitation"), request("respond_elicitation").commandId, "respond_elicitation is ledgered")

        val content = buildJsonObject {
            put("branch", "main")
            put("verbose", true)
        }
        val accept = WsMethods.RespondElicitation.request(
            "e",
            RespondElicitationPayload(AgentId("a"), "elicit-1", ElicitationAction.Accept, content),
        ).payload.jsonObject
        assertEquals(JsonPrimitive("accept"), accept["action"])
        assertEquals(content, accept["content"])

        val decline = WsMethods.RespondElicitation.request(
            "d",
            RespondElicitationPayload(AgentId("a"), "elicit-1", ElicitationAction.Decline),
        ).payload.jsonObject
        assertEquals(setOf("agentId", "requestId", "action"), decline.keys, "a decline carries no content")
        assertEquals(JsonPrimitive("decline"), decline["action"])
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
    fun chatActionsNameTheirChat() {
        val rename = roundTrip("rename_session", WsMethods.RenameSession) as RenameSessionPayload
        assertEquals(RenameSessionPayload(SessionId("sess-79c4aab6"), "Quick fixture chat"), rename)
        assertNull(request("rename_session").commandId)

        val delete = roundTrip("delete_session", WsMethods.DeleteSession) as DeleteSessionPayload
        assertEquals(SessionId("sess-bba60978"), delete.sessionId)
        assertEquals(false, delete.onlyIfEmpty)
        assertEquals(setOf("sessionId"), request("delete_session").payload.jsonObject.keys, "a user's delete is a plain delete")
        val discard = WsMethods.DeleteSession.request("d", DeleteSessionPayload(SessionId("s"), onlyIfEmpty = true)).payload.jsonObject
        assertEquals(JsonPrimitive(true), discard["onlyIfEmpty"])

        val close = roundTrip("close_session", WsMethods.CloseSession) as AgentSessionPayload
        assertEquals(AgentSessionPayload(AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"), SessionId("sess-b9ac9edb")), close)
        assertEquals(CommandId("fixture-close"), request("close_session").commandId, "close_session is ledgered")

        val default = roundTrip("set_default_project", WsMethods.SetDefaultProject) as SetDefaultProjectPayload
        assertEquals(ProjectId("fixture-proj-a"), default.projectId)

        val renamed = roundTrip("update_project", WsMethods.UpdateProject) as UpdateProjectPayload
        assertEquals(UpdateProjectPayload(ProjectId("fixture-proj-b"), "proj-b renamed"), renamed)
    }

    @Test
    fun recordAgentSwitchWritesExactlyTheFiveFieldsTheHostAccepts() {
        val record = roundTrip("record_agent_switch", WsMethods.RecordAgentSwitch) as RecordAgentSwitchPayload
        assertEquals(SessionId("sess-b9ac9edb"), record.sessionId)
        assertEquals(SessionId("sess-bba60978"), record.newSessionId)
        assertEquals(CommandId("fixture-switch"), request("record_agent_switch").commandId, "record_agent_switch is ledgered")
        val summaryOnly = WsMethods.RecordAgentSwitch.request(
            "s",
            RecordAgentSwitchPayload(SessionId("a"), "fake-longrun", "fake-second", SessionId("b"), summaryText = ""),
        ).payload.jsonObject
        assertEquals(
            setOf("sessionId", "fromConfigId", "toConfigId", "newSessionId", "summaryText"),
            summaryOnly.keys,
            "deny_unknown_fields: no key more, and an empty summary is still sent",
        )
    }

    @Test
    fun storeReadNamesItsKey() {
        assertEquals("device/fixture-device/fixture/key", (roundTrip("store_read", WsMethods.StoreRead) as StoreReadPayload).key)
    }

    @Test
    fun storeWriteNamesTheRevisionItCameFrom() {
        assertEquals("device/fixture-device/fixture/key", (roundTrip("store_write", WsMethods.StoreWrite) as StoreWritePayload).key)
        val shared = WsMethods.StoreWrite.request("s", StoreWritePayload("shared/lww/settings/app", JsonObject(emptyMap()), 7)).payload.jsonObject
        assertEquals(setOf("key", "value", "baseRevision"), shared.keys, "deny_unknown_fields: no key more")
        val layout = StoreWritePayload("shared/cas/sidebar/layout", JsonObject(emptyMap()), expected = JsonNull, commandId = "cmd-1")
        assertEquals(
            """{"key":"shared/cas/sidebar/layout","value":{},"expected":null,"commandId":"cmd-1"}""",
            WsMethods.StoreWrite.request("s", layout).payload.toString(),
            "an absent key is expected as null, not left out",
        )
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
        "steer_prompt" to WsMethods.SteerPrompt,
        "cancel_prompt" to WsMethods.CancelPrompt,
        "stop_subagent" to WsMethods.StopSubagent,
        "respond_permission" to WsMethods.RespondPermission,
        "answer_question" to WsMethods.AnswerQuestion,
        "respond_elicitation" to WsMethods.RespondElicitation,
        "store_read" to WsMethods.StoreRead,
        "store_write" to WsMethods.StoreWrite,
        "list_acp_catalog" to WsMethods.ListAcpCatalog,
        "get_acp_agent_overlay" to WsMethods.GetAcpAgentOverlay,
        "spawn_agent" to WsMethods.SpawnAgent,
        "kill_agent" to WsMethods.KillAgent,
        "create_session" to WsMethods.CreateSession,
        "load_session" to WsMethods.LoadSession,
        "resume_session" to WsMethods.ResumeSession,
        "set_model" to WsMethods.SetModel,
        "set_mode" to WsMethods.SetMode,
        "set_config_option" to WsMethods.SetConfigOption,
        "rename_session" to WsMethods.RenameSession,
        "delete_session" to WsMethods.DeleteSession,
        "close_session" to WsMethods.CloseSession,
        "dispose_ephemeral_session" to WsMethods.DisposeEphemeralSession,
        "record_agent_switch" to WsMethods.RecordAgentSwitch,
        "set_default_project" to WsMethods.SetDefaultProject,
        "update_project" to WsMethods.UpdateProject,
        "devices.request_changes" to WsMethods.DevicesRequestChanges,
        "http.invoke" to WsMethods.HttpInvoke,
    )

    /** Second replies to a v1 request, labelled `<request>.<case>`. */
    val replyCases: List<Pair<String, WsMethod<*, *>>> = listOf(
        "steer_prompt.prompt_required" to WsMethods.SteerPrompt,
        "authenticate.device" to WsMethods.AuthenticateDevice,
        "authenticate.routes" to WsMethods.AuthenticateDevice,
        "list_persisted_sessions.quick_chat" to WsMethods.ListPersistedSessions,
    )

    /** ws-event labels this model types; every other label must decode to [SessionEvent.Unknown]. */
    val events: Map<String, KClass<out SessionEvent>> = mapOf(
        "auth_required" to SessionEvent.AuthRequired::class,
        "authChallenge" to SessionEvent.AuthChallengeReceived::class,
        "session_created" to SessionEvent.SessionCreated::class,
        "user_prompt" to SessionEvent.UserPrompt::class,
        "user_steer" to SessionEvent.UserSteered::class,
        "usage_update" to SessionEvent.UsageUpdated::class,
        "message_chunk" to SessionEvent.MessageChunk::class,
        "tool_call" to SessionEvent.ToolCallStarted::class,
        "tool_call_update" to SessionEvent.ToolCallUpdated::class,
        "plan_update" to SessionEvent.PlanUpdated::class,
        "prompt_complete" to SessionEvent.PromptCompleted::class,
        "session_info_update" to SessionEvent.SessionInfoUpdated::class,
        "local_title_generated" to SessionEvent.LocalTitleGenerated::class,
        "agent_working" to SessionEvent.AgentWorking::class,
        "agent_error" to SessionEvent.AgentError::class,
        "permission_request" to SessionEvent.PermissionRequested::class,
        "permission_resolved" to SessionEvent.PermissionResolved::class,
        "models_update" to SessionEvent.ModelsUpdated::class,
        "mode_update" to SessionEvent.ModeUpdated::class,
        "config_options_update" to SessionEvent.ConfigOptionsUpdated::class,
        "background_commands" to SessionEvent.BackgroundCommandsUpdated::class,
        "commands_update" to SessionEvent.CommandsUpdated::class,
        "question_request" to SessionEvent.QuestionRequested::class,
        "question_cancelled" to SessionEvent.QuestionCancelled::class,
        "elicitation_request" to SessionEvent.ElicitationRequested::class,
        "agent_switch" to SessionEvent.AgentSwitched::class,
        "mcp_install_request" to SessionEvent.InstallRequested::class,
        "mcp_install_resolved" to SessionEvent.InstallResolved::class,
        "mcp_registry_changed" to SessionEvent.ConnectorsChanged::class,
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
        "terminals.state",
        "terminals.delta",
    )
}
