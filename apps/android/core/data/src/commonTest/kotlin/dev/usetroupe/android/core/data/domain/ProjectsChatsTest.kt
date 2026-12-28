package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.ChatActivityDelta
import dev.usetroupe.android.core.model.ChatHistoryDelta
import dev.usetroupe.android.core.model.ChatReadMark
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * The drawer's data: the project list, the chats of each project, and their activity. Switching
 * project is a local filter, so the tests also assert that no `watch` or request is repeated when
 * the active project changes.
 */
class ProjectsChatsTest : PlatformTest() {
    private val projA = ProjectId("fixture-proj-a")
    private val projC = ProjectId("fixture-proj-c")

    @Test
    fun `the projects watch fills the list and falls back to the host default`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ProjectsRepository(link, backgroundScope)
        runCurrent()

        link.watchFlow(WsWatchName.Projects).emit(WatchUpdate.Projects(Fixtures.projects(Fixtures.PROJECTS_STATE)))
        runCurrent()

        val state = repo.state.value
        assertTrue(state.loaded)
        assertEquals(listOf("fixture-proj-a", "fixture-proj-c"), state.projects.map { it.id.value })
        assertEquals(projA, state.activeProjectId)
        assertEquals(projA, state.defaultProjectId)
        assertTrue(state.projects[0].canStartChats)
        assertEquals("blue", state.projects[0].color)

        repo.select(projC)
        assertEquals(projC, repo.state.value.activeProjectId)

        // An archived or unknown project cannot become active: fall back to the host default.
        repo.select(ProjectId("gone"))
        assertEquals(projA, repo.state.value.activeProjectId)
    }

    @Test
    fun `a project delta replaces the whole list and keeps a valid pick`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ProjectsRepository(link, backgroundScope)
        runCurrent()
        val watch = link.watchFlow(WsWatchName.Projects)
        watch.emit(WatchUpdate.Projects(Fixtures.projects(Fixtures.PROJECTS_STATE)))
        repo.select(projC)
        runCurrent()

        watch.emit(
            WatchUpdate.Projects(
                Fixtures.projects(
                    """{"projects":[{"id":"fixture-proj-c","name":"Proj C","color":"green","path":"/c","isArchived":false,"isDefault":true}],"defaultProjectId":"fixture-proj-c"}""",
                ),
            ),
        )
        runCurrent()

        assertEquals(listOf("fixture-proj-c"), repo.state.value.projects.map { it.id.value })
        assertEquals(projC, repo.state.value.activeProjectId)
    }

    @Test
    fun `chats join the index with activity and switch project by filtering only`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()

        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(Fixtures.LIST_SESSIONS)))
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity(Fixtures.ACTIVITY_STATE)))
        runCurrent()

        val chats = repo.chats.value
        assertEquals(listOf("sess-da8ce08a", "sess-b9ac9edb"), chats.map { it.id.value })

        val busy = chats.first { it.id.value == "sess-b9ac9edb" }
        assertTrue(busy.busy)
        assertFalse(busy.needsYou)
        assertTrue(busy.unread)
        // Busy outranks unread in the drawer's chip (needs input, then running, then unread).
        assertEquals(ChatActivity.Running, busy.activity)
        assertEquals(ChatTurnEnd(26, "e07754a6"), busy.turnEnd)
        assertEquals("/fixture/work/proj-a", busy.cwd)
        assertEquals("fake-longrun", busy.agentConfigId)
        assertEquals(62L, busy.lastSeq)

        val waiting = chats.first { it.id.value == "sess-da8ce08a" }
        assertEquals(ChatActivity.NeedsYou, waiting.activity)
        assertEquals(projC, waiting.projectId)

        // Per project: a filter over one shared state, no new watch and no request.
        val before = link.calls.size
        val ofA = mutableListOf<ChatSummary>()
        val job = backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { repo.chatsOf(projA).collect { ofA.addAll(it) } }
        runCurrent()
        assertEquals(listOf("sess-b9ac9edb"), ofA.map { it.id.value })
        job.cancel()
        assertEquals(before, link.calls.size)
    }

    @Test
    fun `an empty list of a host that cannot open its chats is no word on what is gone`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        assertFalse(repo.complete.value)

        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(Fixtures.LIST_SESSIONS)))
        assertTrue(repo.complete.value)
        link.keepsChats = false
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(emptyList()))
        assertFalse(repo.complete.value)

        // Connected again, it is asked for the list.
        link.keepsChats = true
        link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(Fixtures.LIST_SESSIONS))
        repo.refresh()
        assertTrue(repo.complete.value)
    }

    @Test
    fun `a chat history delta refetches the index`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(Fixtures.LIST_SESSIONS))
        ChatsRepository(link, backgroundScope)
        runCurrent()
        assertEquals(1, link.callsOf(WsRequestType.ListPersistedSessions).size)

        link.watchFlow(WsWatchName.ChatHistory).emit(
            WatchUpdate.ChatHistoryChanged(ChatHistoryDelta(changed = emptyList())),
        )
        runCurrent()

        // The delta carries ids only, so the repository refetches the list.
        assertEquals(2, link.callsOf(WsRequestType.ListPersistedSessions).size)
    }

    @Test
    fun `a quick chat is grouped apart from its project`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(Fixtures.QUICK_CHAT)))
        runCurrent()

        assertTrue(repo.quickChats.first().single().quick)
        assertFalse(repo.chats.value.single().legacy)

        val ofA = mutableListOf<List<ChatSummary>>()
        val job = backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { repo.chatsOf(projA).collect { ofA.add(it) } }
        runCurrent()
        assertTrue(ofA.last().isEmpty())
        job.cancel()
    }

    @Test
    fun `an activity delta updates one chat`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(Fixtures.LIST_SESSIONS)))
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity(Fixtures.ACTIVITY_STATE)))
        runCurrent()

        link.watchFlow(WsWatchName.ChatActivity).emit(
            WatchUpdate.ChatActivityChanged(
                ChatActivityDelta(
                    sessionId = SessionId("sess-b9ac9edb"),
                    busy = false,
                    needsYou = true,
                    unread = false,
                    turnEnd = ChatTurnEnd(30, "e07754a6"),
                ),
            ),
        )
        runCurrent()

        val chat = repo.chats.value.first { it.id.value == "sess-b9ac9edb" }
        assertFalse(chat.busy)
        assertTrue(chat.needsYou)
        assertEquals(ChatActivity.NeedsYou, chat.activity)
        assertEquals(30L, chat.turnEnd?.seq)
    }

    @Test
    fun `mark read sends the host turn end and clears unread`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(Fixtures.LIST_SESSIONS)))
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity(Fixtures.ACTIVITY_STATE)))
        runCurrent()

        link.respond(
            WsRequestType.MarkChatRead,
            dev.usetroupe.android.core.model.ChatReadMark(SessionId("sess-b9ac9edb"), 26, "e07754a6"),
        )
        val result = repo.markRead(SessionId("sess-b9ac9edb"))
        runCurrent()

        assertEquals(MarkReadResult.Marked, result)
        val call = link.callsOf(WsRequestType.MarkChatRead).single()
        val payload = call.payload as dev.usetroupe.android.core.model.ChatReadMark
        assertEquals(26L, payload.seq)
        assertEquals("e07754a6", payload.logEpoch)
        assertFalse(repo.chats.value.first { it.id.value == "sess-b9ac9edb" }.unread)
    }

    @Test
    fun `mark read without a turn end sends nothing`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(Fixtures.LIST_SESSIONS)))
        runCurrent()

        assertEquals(MarkReadResult.NoMarker, repo.markRead(SessionId("sess-b9ac9edb")))
        assertTrue(link.callsOf(WsRequestType.MarkChatRead).isEmpty())
        assertNull(repo.activityOf(SessionId("sess-b9ac9edb")))
    }

    @Test
    fun `a refused mark read reports its code`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(Fixtures.LIST_SESSIONS)))
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity(Fixtures.ACTIVITY_STATE)))
        runCurrent()
        link.refuse(WsRequestType.MarkChatRead, "unauthorized", "read-only device")

        val result = repo.markRead(SessionId("sess-b9ac9edb"))
        assertNotNull(result as? MarkReadResult.Failed)
        assertEquals("unauthorized", (result as MarkReadResult.Failed).code)
    }

    @Test
    fun `a crew chat opens like a quick one and a started chat names who started it`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        val rows = """[{"storageKey":"crew-1","sessionId":"crew-1","kind":"crew","cwd":"/crew","title":"Dewi","createdAt":1,""" +
            """"lastActivityAt":3,"status":"active","messageCount":1,"toolCount":0,"lastSeq":1,"resumeEligible":true},""" +
            """{"storageKey":"kid","sessionId":"kid","projectId":"fixture-proj-a","startedBy":"crew-1","cwd":"/a","title":"Kid","createdAt":1,""" +
            """"lastActivityAt":2,"status":"active","messageCount":1,"toolCount":0,"lastSeq":1,"resumeEligible":true}]"""
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(rows)))
        runCurrent()

        assertEquals(listOf("crew-1"), repo.quickChats.first().map { it.id.value })
        assertTrue(repo.unfiledChats.first().isEmpty())
        assertNull(repo.quickChats.first().single().startedBy)
        assertEquals(SessionId("crew-1"), repo.chatsOf(projA).first().single().startedBy)
    }

    @Test
    fun `mark all read sends one mark for each unread chat and names the ones that failed`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        val records = """{"sessions":{"a":{"busy":false,"needsYou":false,"unread":true,"turnEnd":{"seq":4,"logEpoch":"e"}},""" +
            """"b":{"busy":false,"needsYou":false,"unread":true,"turnEnd":{"seq":5,"logEpoch":"e"}},""" +
            """"c":{"busy":false,"needsYou":false,"unread":false,"turnEnd":{"seq":6,"logEpoch":"e"}}}}"""
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity(records)))
        runCurrent()
        link.on(WsRequestType.MarkChatRead) { mark ->
            if ((mark as ChatReadMark).sessionId.value == "b") WsResult.Failed(RequestFailure.Closed) else WsResult.Ok(mark)
        }

        val result = repo.markAllRead(listOf("a", "b", "c", "a").map(::SessionId))

        assertEquals(MarkAllReadResult(marked = 1, failed = listOf(SessionId("b"))), result)
        assertEquals(
            listOf(ChatReadMark(SessionId("a"), 4, "e"), ChatReadMark(SessionId("b"), 5, "e")),
            link.callsOf(WsRequestType.MarkChatRead).map { it.payload },
        )
        assertEquals(false, repo.activityOf(SessionId("a"))?.unread)
        assertEquals(true, repo.activityOf(SessionId("b"))?.unread)
    }

    @Test
    fun `mark all read stops after a mark that got no answer and names the rest`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        val ids = (1..40).map { "chat-$it" }
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity(unread(ids))))
        runCurrent()
        link.on(WsRequestType.MarkChatRead) { mark ->
            if ((mark as ChatReadMark).sessionId.value == "chat-3") WsResult.Failed(RequestFailure.Closed) else WsResult.Ok(mark)
        }

        val result = repo.markAllRead(ids.map(::SessionId))

        assertEquals(16, link.callsOf(WsRequestType.MarkChatRead).size)
        assertEquals(15, result.marked)
        assertEquals(listOf("chat-3") + (17..40).map { "chat-$it" }, result.failed.map { it.value })
    }

    @Test
    fun `mark all read goes up to the turn each chat had at the tap`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        val ids = (1..17).map { "chat-$it" }
        val watch = link.watchFlow(WsWatchName.ChatActivity)
        watch.emit(WatchUpdate.ChatActivity(Fixtures.activity(unread(ids))))
        runCurrent()
        link.on(WsRequestType.MarkChatRead) { WsResult.Ok(it as ChatReadMark) }
        val gate = link.hold(WsRequestType.MarkChatRead)

        val result = async { repo.markAllRead(ids.map(::SessionId)) }
        runCurrent()
        // The last chat waits for its turn to be marked; meanwhile it answers again.
        watch.emit(
            WatchUpdate.ChatActivityChanged(
                ChatActivityDelta(SessionId("chat-17"), busy = false, needsYou = false, unread = true, turnEnd = ChatTurnEnd(9, "e")),
            ),
        )
        runCurrent()
        gate.complete(Unit)
        result.await()

        assertEquals(ChatReadMark(SessionId("chat-17"), 4, "e"), link.callsOf(WsRequestType.MarkChatRead).last().payload)
        assertEquals(true, repo.activityOf(SessionId("chat-17"))?.unread)
    }

    private fun unread(ids: List<String>): String =
        ids.joinToString(",", """{"sessions":{""", "}}") {
            """"$it":{"busy":false,"needsYou":false,"unread":true,"turnEnd":{"seq":4,"logEpoch":"e"}}"""
        }

    @Test
    fun `mark all read keeps at most sixteen marks waiting for an answer`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        val ids = (1..40).map { "chat-$it" }
        val records = ids.joinToString(",") { """"$it":{"busy":false,"needsYou":false,"unread":true,"turnEnd":{"seq":4,"logEpoch":"e"}}""" }
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(Fixtures.activity("""{"sessions":{$records}}""")))
        runCurrent()
        link.on(WsRequestType.MarkChatRead) { WsResult.Ok(it as ChatReadMark) }
        val gate = link.hold(WsRequestType.MarkChatRead)

        val result = async { repo.markAllRead(ids.map(::SessionId)) }
        runCurrent()
        assertEquals(16, link.callsOf(WsRequestType.MarkChatRead).size)
        gate.complete(Unit)

        assertEquals(MarkAllReadResult(marked = 40, failed = emptyList()), result.await())
        assertEquals(ids, link.callsOf(WsRequestType.MarkChatRead).map { (it.payload as ChatReadMark).sessionId.value })
    }

    @Test
    fun `a turn that ends while its chat is marked read stays unread`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val repo = ChatsRepository(link, backgroundScope)
        runCurrent()
        val watch = link.watchFlow(WsWatchName.ChatActivity)
        watch.emit(
            WatchUpdate.ChatActivity(
                Fixtures.activity("""{"sessions":{"a":{"busy":false,"needsYou":false,"unread":true,"turnEnd":{"seq":4,"logEpoch":"e"}}}}"""),
            ),
        )
        runCurrent()
        link.respond(WsRequestType.MarkChatRead, ChatReadMark(SessionId("a"), 4, "e"))
        val gate = link.hold(WsRequestType.MarkChatRead)

        val marking = backgroundScope.launch { repo.markRead(SessionId("a")) }
        runCurrent()
        watch.emit(
            WatchUpdate.ChatActivityChanged(
                ChatActivityDelta(SessionId("a"), busy = false, needsYou = false, unread = true, turnEnd = ChatTurnEnd(9, "e")),
            ),
        )
        runCurrent()
        gate.complete(Unit)
        marking.join()

        assertEquals(true, repo.activityOf(SessionId("a"))?.unread)
    }
}
