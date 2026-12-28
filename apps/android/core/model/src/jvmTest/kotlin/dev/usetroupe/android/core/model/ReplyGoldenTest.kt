package dev.usetroupe.android.core.model

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Each v1 reply fixture decodes into its typed payload and encodes back to the same keys. */
class ReplyGoldenTest {
    private fun reply(label: String): WsReply =
        WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, label)) as WsReply

    @Suppress("UNCHECKED_CAST")
    private fun roundTrip(label: String, method: WsMethod<*, *>): Any? {
        val typed = method as WsMethod<Any?, Any?>
        val ok = reply(label) as? WsReply.Ok ?: return null
        val payload = typed.decodeReply(ok)
        val back = TroupeJson.encodeToJsonElement(typed.replySerializer, payload)
        assertSamePayload("ws-reply $label", ok.payload ?: JsonNull, back)
        return payload
    }

    @Test
    fun everyV1ReplyRoundTrips() {
        for ((label, method) in V1.requests + V1.replyCases) roundTrip(label, method)
    }

    @Test
    fun errorRepliesKeepTheirCode() {
        val resume = reply("resume_session") as WsReply.Err
        assertEquals(WsErrorCode.Unsupported, resume.error.code)
        assertEquals("agent does not support session/resume", resume.error.message)
        assertEquals(WsErrorCode.AlreadyResolved, (reply("respond_permission") as WsReply.Err).error.code)
        assertEquals(WsErrorCode.AlreadyResolved, (reply("answer_question") as WsReply.Err).error.code)
    }

    @Test
    fun legacyAuthenticateReplyCarriesPolicy() {
        val auth = roundTrip("authenticate", WsMethods.Authenticate) as AcpAuthenticateReply
        assertEquals(HistoryMode.Server, auth.historyMode)
        assertEquals(WS_PROTOCOL_VERSION, auth.protocolVersion)
        assertEquals(AcpRuntimePolicy(0, 0, 20_000, 75_000), auth.runtimePolicy)
        assertNull(auth.credential)
    }

    @Test
    fun deviceAuthenticateReplyCarriesCapabilitiesAndRoutes() {
        val device = roundTrip("authenticate.device", WsMethods.AuthenticateDevice) as DeviceAuthenticateReply
        assertEquals(DEVICE_AUTH_VERSION, device.version)
        assertEquals(AuthHost("host-fixture", "Fixture host", "host-key", 1), device.host)
        assertEquals(AuthDevice(DeviceId("device-approved"), DeviceApproval.Approved, DeviceAccess.FullControl), device.device)
        assertEquals(DeviceAuthCapabilities(write = true, hostLocal = false), device.capabilities)
        assertNull(device.routes)

        val routed = roundTrip("authenticate.routes", WsMethods.AuthenticateDevice) as DeviceAuthenticateReply
        assertFalse(routed.capabilities.write)
        assertEquals(DeviceAccess.ViewOnly, routed.device.access)
        assertEquals(listOf(RouteKind.Lan, RouteKind.Tunnel), routed.routes?.map { it.kind })
        assertEquals("http://192.168.1.20:7777", routed.routes?.first()?.url)

        val status = roundTrip("get_auth_status", WsMethods.GetAuthStatus) as DeviceAuthStatus
        assertEquals(DeviceApproval.Pending, status.approval)
    }

    @Test
    fun watchRepliesCarryTheRevision() {
        val watch = roundTrip("watch", WsMethods.Watch) as WsWatchReply
        assertEquals(WatchRevision("b1c572ea-d855-41f1-99b8-bf68415f970d", 1), watch.revision)
        assertEquals(WsWatchName.Projects, watch.watch)
        val unwatch = roundTrip("unwatch", WsMethods.Unwatch) as UnwatchReply
        assertEquals(WsWatchName.Store, unwatch.watch)
    }

    @Test
    fun chatIndexHoldsSummaries() {
        @Suppress("UNCHECKED_CAST")
        val sessions = roundTrip("list_persisted_sessions", WsMethods.ListPersistedSessions) as List<PersistedSessionSummary>
        assertEquals(2, sessions.size)
        val first = sessions.first()
        assertEquals(SessionId("sess-da8ce08a"), first.sessionId)
        assertEquals("config:fake-longrun", first.stableAgentNamespace)
        assertEquals(ProjectId("fixture-proj-c"), first.projectId)
        assertEquals(TitleSource.DerivedFirstMessage, first.titleSource)
        assertEquals(PersistedSessionStatus.Active, first.status)
        assertEquals(1795449264505L, first.lastActivityAt)
        assertEquals(16L, first.lastSeq)
        assertEquals("Opus 5.5", first.modelName)
        assertTrue(first.resumeEligible)
        assertNull(first.kind)

        @Suppress("UNCHECKED_CAST")
        val quick = (roundTrip("list_persisted_sessions.quick_chat", WsMethods.ListPersistedSessions) as List<PersistedSessionSummary>).single()
        assertEquals("quick", quick.kind)
        assertEquals("qc-fixture", quick.quickChatId)
    }

    @Test
    fun agentListCarriesCapabilities() {
        @Suppress("UNCHECKED_CAST")
        val agent = (roundTrip("list_agents", WsMethods.ListAgents) as List<WsAgentSummary>).single()
        assertEquals(AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"), agent.id)
        assertEquals("config:fake-longrun", agent.namespace)
        assertEquals(true, agent.capabilities.loadSession)
        assertEquals(SessionCapabilities(), agent.capabilities.sessionCapabilities)
        assertNull("an empty sessionCapabilities does not advertise resume", agent.capabilities.sessionCapabilities?.resume)
        assertEquals(WsRequestType.LoadSession, agent.capabilities.reopenMethod)
        assertEquals(false, agent.capabilities.promptCapabilities?.image)
        assertEquals(emptyList<SessionId>(), agent.ownsSession)
        assertEquals(AgentBackgroundCommands(0, emptyMap()), agent.backgroundCommands)
    }

    @Test
    fun subscribeAndSnapshotCarryTheCursor() {
        val live = roundTrip("subscribe", WsMethods.Subscribe) as SessionSubscribeReply
        assertEquals("e07754a6-7529-42cf-9d37-1f82a4298cc2", live.logEpoch)
        assertEquals(1L, live.headSeq)
        assertEquals(0L, live.replayed)
        assertEquals(emptyList<SessionEvent.PermissionRequested>(), live.pendingPermissions)

        val open = roundTrip("open_persisted_session", WsMethods.OpenPersistedSession) as SessionSubscribeReply
        assertEquals(63L, open.replayed)

        val snapshot = roundTrip("recover_session_snapshot", WsMethods.RecoverSessionSnapshot) as SessionSnapshot
        assertEquals(63L, snapshot.watermark)
        assertEquals(63L, snapshot.headSeq)
        assertEquals(listOf(1L, 2L, 3L), snapshot.events.map { it.seq })
        val typed = snapshot.events.map { it.decode() }
        assertTrue(typed[0] is SessionEvent.SessionCreated)
        assertEquals(TurnId("fixture-turn-1"), (typed[1] as SessionEvent.UserPrompt).turnId)
        assertEquals(200_000L, (typed[2] as SessionEvent.UsageUpdated).size)

        val cursor = roundTrip("get_session_cursor", WsMethods.GetSessionCursor) as SessionCursorReply
        assertEquals(1L, cursor.watermark)
        assertEquals(1L, cursor.headSeq)
    }

    @Test
    fun historyPagesHoldMessagesAndSummaries() {
        val tail = roundTrip("get_session_payload_tail", WsMethods.GetSessionPayloadTail) as MaterializedSessionPayload
        assertEquals(SessionId("sess-b9ac9edb"), tail.metadata.id)
        assertEquals(62L, tail.metadata.lastSeq)
        assertEquals("fixture-proj-a", tail.metadata.projectId)
        assertEquals(false, tail.metadata.turnActive)
        assertEquals(listOf("snapshot:agent:55", "snapshot:agent:62"), tail.messages.map { it.id })
        assertEquals(ChunkRole.Agent, tail.messages.first().role)
        assertEquals("[ANSWERED elicitation cancel]", (tail.messages.last().blocks.single() as ContentBlock.Text).text)
        val edit = tail.toolCalls!!.first()
        assertEquals(ToolKind.Edit, edit.kind)
        assertEquals(DiffStat(10, 0), edit.diffStat)
        assertTrue(edit.restoredSummary)
        assertNull(tail.exhausted)

        val before = roundTrip("get_session_payload_before", WsMethods.GetSessionPayloadBefore) as MaterializedSessionPayload
        assertEquals(false, before.exhausted)
        assertEquals(1L, before.metadata.messageCount)
        assertNull("a before page trims metadata", before.metadata.agentId)
        assertNull(before.toolCalls)

        val full = roundTrip("get_session_payload", WsMethods.GetSessionPayload) as MaterializedSessionPayload
        assertTrue(full.messages.isNotEmpty())
    }

    @Test
    fun sendPromptReplyIsTheStopReason() {
        assertEquals(
            SendPromptReply.Completed(StopReason.EndTurn),
            roundTrip("send_prompt", WsMethods.SendPrompt),
        )
        val receipt = WsMethods.SendPrompt.decodeReply(WsReply.Ok("p", JsonObject(mapOf("receipt" to JsonPrimitive("in_progress")))))
        assertEquals(SendPromptReply.Receipt(PromptReceipt.InProgress), receipt)
    }

    @Test
    fun steerPromptReplyNamesItsOutcome() {
        assertEquals(SteerPromptReply(SteerOutcome.Injected), roundTrip("steer_prompt", WsMethods.SteerPrompt))
        assertEquals(
            SteerPromptReply(SteerOutcome.PromptRequired, "noRunningTurn"),
            roundTrip("steer_prompt.prompt_required", WsMethods.SteerPrompt),
        )
    }

    @Test
    fun anAgentCanSteerOnlyWhenItSaysSo() {
        fun canSteer(json: String) = TroupeJson.decodeFromString(AgentCapabilities.serializer(), json).canSteer
        assertTrue(canSteer("""{"loadSession":true,"_meta":{"steering":{"supported":true}}}"""))
        assertFalse(canSteer("""{"_meta":{"steering":{"supported":false}}}"""))
        assertFalse(canSteer("""{"_meta":{"steering":true}}"""))
        assertFalse(canSteer("""{"loadSession":true}"""))
    }

    @Test
    fun mutationsAnswerEmptyObjects() {
        for (label in listOf("ping", "cancel_prompt", "set_model", "set_mode")) {
            assertEquals(label, Empty, roundTrip(label, V1.requests.toMap().getValue(label)))
        }
        val mark = roundTrip("mark_chat_read", WsMethods.MarkChatRead) as ChatReadMark
        assertEquals(62L, mark.seq)
        assertEquals(63L, reply("mark_chat_read").visibleAt)
    }

    @Test
    fun chatActionRepliesTypeTheirOutcome() {
        val renamed = roundTrip("rename_session", WsMethods.RenameSession) as RenameSessionReply
        assertEquals(RenameSessionReply(SessionId("sess-79c4aab6"), "Quick fixture chat"), renamed)
        assertEquals(DeleteSessionReply(deleted = true), roundTrip("delete_session", WsMethods.DeleteSession))
        assertEquals(Empty, roundTrip("set_default_project", WsMethods.SetDefaultProject))
        assertEquals(Empty, roundTrip("update_project", WsMethods.UpdateProject))
        val close = reply("close_session") as WsReply.Err
        assertEquals(WsErrorCode.Unsupported, close.error.code)
        assertEquals("agent does not support session/close", close.error.message)
    }

    @Test
    fun deleteReplyReadsEveryHostShape() {
        fun decode(payload: JsonElement) = WsMethods.DeleteSession.decodeReply(WsReply.Ok("d", payload))
        assertEquals(DeleteSessionReply(deleted = false), decode(JsonObject(mapOf("deleted" to JsonPrimitive(false)))))
        assertEquals(
            DeleteSessionReply(deleted = false, kept = true),
            decode(JsonObject(mapOf("deleted" to JsonPrimitive(false), "kept" to JsonPrimitive(true)))),
        )
        assertEquals(DeleteSessionReply(deleted = true), decode(JsonPrimitive(true)))
    }

    @Test
    fun composerRepliesTypeTheirLists() {
        @Suppress("UNCHECKED_CAST")
        val options = roundTrip("set_config_option", WsMethods.SetConfigOption) as List<SessionConfigOption>
        val thinking = options.single { it.category == ConfigOptionCategory.ThoughtLevel }
        assertEquals(JsonPrimitive("high"), thinking.currentValue)
        assertEquals(listOf("low", "medium", "high"), thinking.flatOptions.map { it.value })
        assertEquals(SessionConfigOption.TYPE_SELECT, thinking.type)

        val spawn = roundTrip("spawn_agent", WsMethods.SpawnAgent) as SpawnOutcome
        assertEquals("config:fake-longrun", spawn.stableNamespace)
        assertFalse(spawn.hostAuthReady)

        val created = roundTrip("create_session", WsMethods.CreateSession) as NewSessionOutcome
        assertEquals(SessionId("sess-b9ac9edb"), created.sessionId)
        assertNull(created.models)

        assertEquals(SessionReopenOutcome(), roundTrip("load_session", WsMethods.LoadSession))

        val catalog = roundTrip("list_acp_catalog", WsMethods.ListAcpCatalog) as AcpCatalog
        assertEquals("linux", catalog.host.os)
        val amp = catalog.agents.single { it.id == "amp-acp" }
        assertEquals(CatalogAgentStatus.InstallRequired, amp.status)
        assertEquals(CatalogSource.Bundled, amp.source)
        assertEquals(3, amp.platformTargets.size)

        val overlay = roundTrip("get_acp_agent_overlay", WsMethods.GetAcpAgentOverlay) as AgentOverlayPresentation
        assertEquals(OverlaySource.Network, overlay.source)
        assertEquals("#D97757", overlay.overrides.first().brandColor?.dark)
        assertEquals("Gemini CLI", overlay.overrides[1].name)

        val store = roundTrip("store_read", WsMethods.StoreRead) as StoreReadReply
        assertEquals(1L, store.revision)
        assertEquals("fixture-tab", store.clientInstanceId)
    }
}
