package dev.usetroupe.android.core.model

import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Each v1 watch fixture types into its [WatchUpdate] and encodes back to the same body. */
class WatchGoldenTest {
    private fun frame(label: String): WsWatchFrame =
        WsCodec.decodeServerFrame(Fixtures.frame(WATCHES, label)) as WsWatchFrame

    private fun body(frame: WsWatchFrame): JsonElement = when (frame) {
        is WsWatchFrame.State -> frame.state
        is WsWatchFrame.Delta -> frame.delta
    }

    private fun reencode(update: WatchUpdate): JsonElement = when (update) {
        is WatchUpdate.Projects -> TroupeJson.encodeToJsonElement(ProjectList.serializer(), update.list)
        is WatchUpdate.ChatHistoryState ->
            TroupeJson.encodeToJsonElement(ListSerializer(PersistedSessionSummary.serializer()), update.sessions)
        is WatchUpdate.ChatHistoryChanged -> TroupeJson.encodeToJsonElement(ChatHistoryDelta.serializer(), update.delta)
        is WatchUpdate.ChatActivity -> TroupeJson.encodeToJsonElement(ChatActivityState.serializer(), update.state)
        is WatchUpdate.ChatActivityChanged ->
            TroupeJson.encodeToJsonElement(ChatActivityDelta.serializer(), update.delta)
        is WatchUpdate.AgentsState ->
            TroupeJson.encodeToJsonElement(ListSerializer(WsAgentSummary.serializer()), update.agents)
        is WatchUpdate.AgentsChanged -> TroupeJson.encodeToJsonElement(AgentsDelta.serializer(), update.delta)
        is WatchUpdate.Store -> TroupeJson.encodeToJsonElement(StoreWatchState.serializer(), update.state)
        is WatchUpdate.ChatDetails -> TroupeJson.encodeToJsonElement(ChatDetailsState.serializer(), update.state)
        is WatchUpdate.ChatDetailsChanged ->
            TroupeJson.encodeToJsonElement(ChatDetailsDelta.serializer(), update.delta)
        is WatchUpdate.Terminals -> TroupeJson.encodeToJsonElement(TerminalsWatchState.serializer(), update.state)
        else -> error("not a typed watch body: $update")
    }

    @Test
    fun everyV1WatchRoundTrips() {
        for (label in V1.watches) {
            val frame = frame(label)
            val update = frame.decode()
            assertTrue("ws-watch $label is typed, got $update", update !is WatchUpdate.Unknown && update !is WatchUpdate.Malformed)
            assertSamePayload("ws-watch $label", body(frame), reencode(update))
        }
    }

    @Test
    fun otherWatchesStayUnknown() {
        val typed = { label: String -> label in V1.watches || label.startsWith("chat_details.") }
        for (label in Fixtures.frames(WATCHES).keys.filterNot(typed)) {
            assertTrue("ws-watch $label is not modelled", frame(label).decode() is WatchUpdate.Unknown)
        }
    }

    @Test
    fun projectsCarryTheFullList() {
        val state = frame("projects.state")
        assertEquals(WatchRevision("b1c572ea-d855-41f1-99b8-bf68415f970d", 1), state.revision)
        val list = (state.decode() as WatchUpdate.Projects).list
        assertEquals(listOf(ProjectId("fixture-proj-a"), ProjectId("fixture-proj-c")), list.projects.map { it.id })
        assertEquals("/fixture/work/proj-a", list.projects.first().path)
        assertEquals("blue", list.projects.first().color)
        assertNull(list.defaultProjectId)
        val delta = (frame("projects.delta").decode() as WatchUpdate.Projects).list
        assertEquals(3, delta.projects.size)
        assertEquals(2L, frame("projects.delta").revision.n)
    }

    @Test
    fun terminalsCarryTheProjectsWholeSet() {
        assertEquals(WatchUpdate.Terminals(TerminalsWatchState(emptyList())), frame("terminals.state").decode())
        val delta = (frame("terminals.delta").decode() as WatchUpdate.Terminals).state
        assertEquals(
            listOf(TerminalSetEntry("terminal-1795449248103-0", "fixture-proj-a", "/fixture/work/proj-w", attached = false)),
            delta.terminals,
        )
    }

    @Test
    fun chatHistoryDeltaCarriesIdsOnly() {
        assertEquals(WatchUpdate.ChatHistoryState(emptyList()), frame("chat_history.state").decode())
        val changed = (frame("chat_history.delta").decode() as WatchUpdate.ChatHistoryChanged).delta
        assertEquals(listOf(SessionId("sess-b9ac9edb")), changed.changed)
        assertNull(changed.event)
    }

    @Test
    fun chatActivityDeltaIsOneRecord() {
        assertEquals(WatchUpdate.ChatActivity(ChatActivityState(emptyMap())), frame("chat_activity.state").decode())
        val delta = (frame("chat_activity.delta").decode() as WatchUpdate.ChatActivityChanged).delta
        assertEquals(SessionId("sess-b9ac9edb"), delta.sessionId)
        assertEquals(ChatActivityRecord(busy = true, needsYou = false, unread = false, turnEnd = null, projectId = ProjectId("fixture-proj-a")), delta.record)
    }

    @Test
    fun agentsAndStore() {
        assertEquals(WatchUpdate.AgentsState(emptyList()), frame("agents.state").decode())
        val spawned = (frame("agents.delta.agent_spawned").decode() as WatchUpdate.AgentsChanged).delta
        assertEquals(AgentsWatchEvent.AgentSpawned, spawned.event)
        val gone = (frame("agents.delta.agent_disconnected").decode() as WatchUpdate.AgentsChanged).delta
        assertEquals(AgentsWatchEvent.AgentDisconnected, gone.event)
        assertEquals("killed", (gone.payload as JsonObject)["reason"]?.let { (it as JsonPrimitive).content })

        assertEquals(WatchUpdate.Store(StoreWatchState(exists = false)), frame("store.state").decode())
        val stored = (frame("store.delta").decode() as WatchUpdate.Store).state
        assertTrue(stored.exists)
        assertEquals("device/fixture-device/fixture/key", frame("store.delta").scope)
    }
}
