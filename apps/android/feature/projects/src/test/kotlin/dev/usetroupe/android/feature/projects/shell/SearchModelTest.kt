package dev.usetroupe.android.feature.projects.shell

import java.time.Instant
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

/** What search finds, and what the sheet behind the header counts. */
class SearchModelTest {
    private val now = Instant.parse("2026-12-20T09:41:00Z").toEpochMilli()

    private fun chat(id: String, minutesAgo: Int, change: HomeChat.() -> HomeChat = { this }) =
        HomeChat(id = id, title = id, projectId = "web", projectName = "troupe-web", updatedAt = now - minutesAgo * 60_000L).change()

    private val chats = listOf(
        chat("Move uploads", 50) { copy(branch = "object-store", projectId = "api", projectName = "api-server") },
        chat("Fix login", 2) { copy(status = RowStatus.Working, agentName = "Claude Code", model = "Opus 5.6") },
        chat("Clean the cache", 0) { copy(status = RowStatus.NeedsYou, agentName = "Codex") },
        chat("Regex", 30) { copy(unread = true, quick = true, projectId = null, projectName = null) },
        chat("Old login page", 9) { copy(archived = true, unread = true) },
    )

    private fun find(query: String, filter: SearchFilter? = null) =
        SearchModel.build(chats, query, filter, now, ZoneOffset.UTC, Locale.US).map { it.title }

    @Test
    fun everyChatButTheArchivedOnesNewestFirstUntilSomethingIsAsked() =
        assertEquals(listOf("Clean the cache", "Fix login", "Regex", "Move uploads"), find(" "))

    @Test
    fun titleAgentBranchModelAndProjectMatch() {
        assertEquals(listOf("Fix login"), find("LOGIN"))
        assertEquals(listOf("Clean the cache"), find("codex"))
        assertEquals(listOf("Move uploads"), find("object-st"))
        assertEquals(listOf("Fix login"), find("opus"))
        assertEquals(listOf("Move uploads"), find("api-server"))
        assertEquals("every word counts", listOf("Fix login"), find("claude fix"))
        assertEquals(emptyList<String>(), find("claude cache"))
    }

    @Test
    fun aFilterIsOneStateAndTheArchivedShowOnlyUnderTheirs() {
        assertEquals(listOf("Clean the cache"), find("", SearchFilter.NeedsYou))
        assertEquals(listOf("Fix login"), find("", SearchFilter.Working))
        assertEquals(listOf("Regex"), find("", SearchFilter.Unread))
        assertEquals(listOf("Old login page"), find("login", SearchFilter.Archived))
    }

    @Test
    fun aRowSaysWhereTheChatLivesAndItsBranch() {
        val row = SearchModel.build(chats, "uploads", null, now, ZoneOffset.UTC, Locale.US).single()
        assertEquals(listOf("api-server"), row.meta)
        assertEquals("object-store", row.branch)
        assertEquals("50m", row.trailing)
    }

    @Test
    fun theSheetCountsEachChoiceWithoutTheArchivedChats() {
        val counts = ScopeCounts.of(chats)
        assertEquals(ChatCounts(chats = 4, needYou = 1, working = 1), counts.all)
        assertEquals(ChatCounts(chats = 1), counts.quick)
        assertEquals(mapOf("api" to ChatCounts(chats = 1), "web" to ChatCounts(chats = 2, needYou = 1, working = 1)), counts.byProject)
    }
}
