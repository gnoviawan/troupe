package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsWatchName
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class ProjectChangesRepositoryTest : PlatformTest() {
    private fun stat(added: Int) = WorkspaceResult.Ok(GitDiffStat(added, 0, emptyMap(), "/work/web"))

    private fun chat(id: String, cwd: String, more: String = "") =
        """{"storageKey":"$id","sessionId":"$id","projectId":"p","cwd":"$cwd","title":"$id","createdAt":1,"lastActivityAt":1,""" +
            """"status":"active","messageCount":1,"toolCount":0,"lastSeq":1,"resumeEligible":true$more}"""

    private fun ended(id: String, seq: Long) = Fixtures.watch(
        """{"type":"watch","watch":"chat_activity","scope":"","revision":{"hostEpoch":"e","n":$seq},""" +
            """"delta":{"sessionId":"$id","busy":false,"needsYou":false,"unread":true,"turnEnd":{"seq":$seq,"logEpoch":"e"}}}""",
    )

    @Test
    fun `a folder is read when it shows and again when a turn ends in it`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = ChatsRepository(link, backgroundScope)
        runCurrent()
        val rows = "[${chat("in", "/work/web")},${chat("beside", "/work/website")},${chat("tree", "/work/web", ""","worktreePath":"/trees/x"""")}]"
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions(rows)))
        runCurrent()

        val asked = mutableListOf<String>()
        val changes = ProjectChangesRepository(chats, backgroundScope) { folder ->
            asked += folder
            stat(added = asked.size)
        }
        val web = changes.of("/work/web")
        assertTrue(asked.isEmpty())

        backgroundScope.launch { web.collect {} }
        backgroundScope.launch { changes.of("/work/web").collect {} }
        runCurrent()
        assertEquals(listOf("/work/web"), asked)
        assertEquals(1, web.value?.added)

        val activity = link.watchFlow(WsWatchName.ChatActivity)
        activity.emit(ended("beside", 2))
        activity.emit(ended("tree", 3))
        runCurrent()
        assertEquals(1, asked.size)

        activity.emit(ended("in", 4))
        runCurrent()
        assertEquals(listOf("/work/web", "/work/web"), asked)
        assertEquals(2, web.value?.added)
    }

    @Test
    fun `a lost connection keeps the last numbers and a folder without git has none`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val chats = ChatsRepository(link, backgroundScope)
        runCurrent()
        link.watchFlow(WsWatchName.ChatHistory).emit(WatchUpdate.ChatHistoryState(Fixtures.sessions("[${chat("in", "/work/web")}]")))
        var answer: WorkspaceResult<GitDiffStat> = stat(added = 7)
        val web = ProjectChangesRepository(chats, backgroundScope) { answer }.of("/work/web")
        backgroundScope.launch { web.collect {} }
        runCurrent()
        val activity = link.watchFlow(WsWatchName.ChatActivity)

        answer = WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "offline")
        activity.emit(ended("in", 2))
        runCurrent()
        assertEquals(7, web.value?.added)

        answer = WorkspaceResult.Failed("NOT_A_REPO", "not a git repository")
        activity.emit(ended("in", 3))
        runCurrent()
        assertNull(web.value)
    }
}
