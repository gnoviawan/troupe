package dev.usetroupe.android.feature.projects.shell

import java.time.Instant
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Home's layout from the chat list: sections, their order, the chips and the times. */
class HomeModelTest {
    private val zone = ZoneOffset.UTC
    private val now = Instant.parse("2026-12-20T09:41:00Z").toEpochMilli()
    private val minute = 60_000L
    private val hour = 60 * minute

    private val projects = listOf(
        ProjectEntry(id = "web", name = "troupe-web"),
        ProjectEntry(id = "api", name = "api-server"),
        ProjectEntry(id = "old", name = "archived-one", archived = true),
    )

    private fun chat(id: String, ago: Long, project: String? = "web", status: RowStatus = RowStatus.Idle, quick: Boolean = false, legacy: Boolean = false) =
        HomeChat(
            id = id,
            title = id,
            projectId = project,
            projectName = projects.firstOrNull { it.id == project }?.name,
            quick = quick,
            legacy = legacy,
            status = status,
            updatedAt = now - ago,
        )

    private val chats = listOf(
        chat("waiting-long", 3 * hour, status = RowStatus.NeedsYou),
        chat("working-api", 2 * minute, project = "api", status = RowStatus.Working),
        chat("waiting-now", 10_000, status = RowStatus.NeedsYou),
        chat("failed", 30 * minute, status = RowStatus.Failed),
        chat("yesterday", 20 * hour),
        chat("quick", 5 * minute, project = null, quick = true),
        chat("legacy", 40 * 24 * hour, project = null, legacy = true),
        chat("working-web", 1 * minute, status = RowStatus.Working),
    )

    private fun build(filter: ChatFilter = ChatFilter.All, list: List<HomeChat> = chats, loaded: Boolean = true) =
        HomeModel.build(list, projects, filter, loaded, now, zone, Locale.US)

    private fun HomeLists.ids() = sections.associate { section -> section.kind to section.rows.map { it.id } }

    @Test
    fun needsYouComesFirstThenWorkingThenRecentByDayNewestFirst() {
        assertEquals(
            mapOf(
                HomeSectionKind.NeedsYou to listOf("waiting-now", "waiting-long"),
                HomeSectionKind.Working to listOf("working-web", "working-api"),
                HomeSectionKind.Today to listOf("quick", "failed"),
                HomeSectionKind.Yesterday to listOf("yesterday"),
                HomeSectionKind.Earlier to listOf("legacy"),
            ),
            build().ids(),
        )
        assertEquals(HomeSectionKind.entries, build().sections.map { it.kind })
    }

    @Test
    fun rowsSayWhereTheChatLivesOnlyWhenEveryProjectShows() {
        val rows = build().sections.flatMap { it.rows }.associateBy { it.id }
        assertEquals(listOf("api-server"), rows.getValue("working-api").meta)
        assertEquals(listOf("Quick chat"), rows.getValue("quick").meta)
        assertEquals(listOf("No project"), rows.getValue("legacy").meta)
        assertTrue(build(ChatFilter.Project("web")).sections.flatMap { it.rows }.all { it.meta.isEmpty() })
    }

    @Test
    fun theFiltersShowOneProjectOrTheQuickChatsAndHideLegacyChats() {
        assertEquals(
            mapOf(
                HomeSectionKind.NeedsYou to listOf("waiting-now", "waiting-long"),
                HomeSectionKind.Working to listOf("working-web"),
                HomeSectionKind.Today to listOf("failed"),
                HomeSectionKind.Yesterday to listOf("yesterday"),
            ),
            build(ChatFilter.Project("web")).ids(),
        )
        assertEquals(mapOf(HomeSectionKind.Today to listOf("quick")), build(ChatFilter.Quick).ids())
    }

    @Test
    fun chipsCountEachProjectAndSkipEmptyAndArchivedOnes() {
        val list = chats + chat("in-archived", hour, project = "old")
        assertEquals(
            listOf("All", "troupe-web, 5 chats", "api-server, 1 chat", "Quick"),
            HomeModel.chips(list, projects, ChatFilter.All).map { it.a11yLabel },
        )
        val noQuick = chats.filterNot { it.quick }
        val pickedEmpty = HomeModel.chips(noQuick.filter { it.projectId == "web" }, projects, ChatFilter.Project("api"))
        assertEquals(listOf("All", "troupe-web", "api-server"), pickedEmpty.map { it.label })
        assertEquals("the picked chip shows even with no chats", listOf(false, false, true), pickedEmpty.map { it.selected })
    }

    @Test
    fun anEmptyFilterSaysSoAndAnEmptyComputerIsTheFirstDayOnceLoaded() {
        val onlyWeb = chats.filter { it.projectId == "web" }
        assertEquals("No chats in api-server yet.", build(ChatFilter.Project("api"), onlyWeb).emptyMessage)
        assertNull(build().emptyMessage)
        assertTrue(build(list = emptyList()).firstDay)
        assertFalse("still loading is not a first day", build(list = emptyList(), loaded = false).firstDay)
        assertTrue(build(list = emptyList()).chips.isEmpty())
    }

    @Test
    fun rowTimesAreRelativeForAnHourThenClockThenDate() {
        assertEquals("now", rowTime(now - 10_000, now, zone, Locale.US))
        assertEquals("5m", rowTime(now - 5 * minute, now, zone, Locale.US))
        assertEquals("7:23 AM", rowTime(Instant.parse("2026-12-20T07:23:00Z").toEpochMilli(), now, zone, Locale.US).replace('\u202F', ' '))
        assertEquals("Yesterday", rowTime(now - 20 * hour, now, zone, Locale.US))
        assertEquals("Nov 10", rowTime(Instant.parse("2026-11-10T12:00:00Z").toEpochMilli(), now, zone, Locale.US))
        assertEquals("Dec 1, 2025", rowTime(Instant.parse("2025-12-01T12:00:00Z").toEpochMilli(), now, zone, Locale.US))
        assertEquals("", rowTime(0L, now, zone, Locale.US))
    }

    @Test
    fun aRowReadsAsOneSentenceTitleFirst() {
        val row = ChatRowUi(id = "c", title = "Fix the flaky login test", status = RowStatus.NeedsYou, unread = true, meta = listOf("troupe-web"), trailing = "now")
        assertEquals("Fix the flaky login test, Needs you, unread, troupe-web, now", row.label)
        assertEquals("Fix it, 13 added, 1 removed", ChatRowUi(id = "d", title = "Fix it", diff = DiffStat(13, 1)).label)
    }

    @Test
    fun searchMatchesTitlesAcrossProjectsGroupedInProjectOrder() {
        val results = SearchModel.build(chats, projects, "w", "Studio", now, zone, Locale.US)
        assertEquals(listOf("troupe-web", "api-server"), results.groups.map { it.label })
        assertEquals(listOf("waiting-now", "working-web", "waiting-long"), results.groups[0].rows.map { it.id })
        assertEquals("No chats on Studio match “zzz”", SearchModel.build(chats, projects, "zzz", "Studio", now, zone).emptyMessage)
        assertTrue(SearchModel.build(chats, projects, "  ", "Studio", now, zone).groups.isEmpty())
    }

    @Test
    fun anArchivedChatLeavesHomeAndItsCountsAndSearchListsItLast() {
        val put = chats.map { if (it.id == "working-web" || it.id == "quick") it.copy(archived = true) else it }
        assertEquals(
            mapOf(
                HomeSectionKind.NeedsYou to listOf("waiting-now", "waiting-long"),
                HomeSectionKind.Working to listOf("working-api"),
                HomeSectionKind.Today to listOf("failed"),
                HomeSectionKind.Yesterday to listOf("yesterday"),
                HomeSectionKind.Earlier to listOf("legacy"),
            ),
            build(list = put).ids(),
        )
        assertEquals(listOf("All", "troupe-web, 4 chats", "api-server, 1 chat"), build(list = put).chips.map { it.a11yLabel })
        val found = SearchModel.build(put, projects, "w", "Studio", now, zone, Locale.US)
        assertEquals(listOf("troupe-web", "api-server", "Archived"), found.groups.map { it.label })
        assertEquals(listOf("working-web"), found.groups.last().rows.map { it.id })
    }

    @Test
    fun aComputerWithOnlyArchivedChatsHasNoFirstDay() {
        val home = build(list = listOf(chat("done", hour).copy(archived = true)))
        assertFalse(home.firstDay)
        assertEquals("No chats yet.", home.emptyMessage)
    }
}
