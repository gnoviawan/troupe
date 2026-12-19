package dev.usetroupe.android.feature.projects.shell

import java.time.Instant
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Grouping, searching and time formatting of the drawer's chat list. */
class ChatListTest {
    private val now = Instant.parse("2026-12-19T09:00:00Z").toEpochMilli()
    private fun at(iso: String) = Instant.parse(iso).toEpochMilli()

    private fun chat(
        id: String,
        createdAt: Long,
        open: Boolean = false,
        quick: Boolean = false,
        legacy: Boolean = false,
        title: String = id,
    ) = ChatEntry(
        id = id,
        title = title,
        createdAt = createdAt,
        open = open,
        quick = quick,
        legacy = legacy,
    )

    @Test
    fun openChatsGroupUnderActiveFirst() {
        val model = ChatList.build(
            chats = listOf(
                chat("history", at("2026-12-19T08:00:00Z")),
                chat("open", at("2026-12-19T08:00:00Z"), open = true),
            ),
            query = "",
            nowMs = now,
            zone = ZoneOffset.UTC,
        )
        assertEquals(listOf(ChatGroup.Active, ChatGroup.Today), model.sections.map { it.group })
        assertEquals(listOf("open"), model.sections.first().chats.map { it.id })
        assertNull(model.emptyMessage)
    }

    @Test
    fun groupsRunActiveThenRecencyThenQuickChats() {
        val model = ChatList.build(
            chats = listOf(
                chat("quick", at("2026-12-19T07:00:00Z"), quick = true),
                chat("older", at("2026-12-03T07:00:00Z")),
                chat("today", at("2026-12-19T07:00:00Z")),
                chat("yesterday", at("2026-12-18T22:00:00Z")),
                chat("open", at("2026-12-18T07:00:00Z"), open = true),
            ),
            query = "",
            nowMs = now,
            zone = ZoneOffset.UTC,
        )
        assertEquals(
            listOf(
                ChatGroup.Active,
                ChatGroup.Today,
                ChatGroup.Yesterday,
                ChatGroup.Earlier,
                ChatGroup.QuickChats,
            ),
            model.sections.map { it.group },
        )
        assertTrue(!model.showQuickChatsHeading)
    }

    @Test
    fun legacyChatsKeepTheirOwnGroupAtTheEnd() {
        val model = ChatList.build(
            chats = listOf(chat("legacy", at("2024-01-01T00:00:00Z"), legacy = true)),
            query = "",
            nowMs = now,
            zone = ZoneOffset.UTC,
        )
        assertEquals(listOf(ChatGroup.OlderChats), model.sections.map { it.group })
    }

    @Test
    fun theQuickChatsHeadingStaysWhenThereAreNone() {
        val model = ChatList.build(
            chats = listOf(chat("today", at("2026-12-19T07:00:00Z"))),
            query = "",
            nowMs = now,
            zone = ZoneOffset.UTC,
        )
        assertTrue(model.showQuickChatsHeading)
    }

    @Test
    fun aSearchHidesTheQuickChatsHeadingAndFiltersTitles() {
        val chats = listOf(
            chat("a", at("2026-12-19T07:00:00Z"), title = "Fix the DRAWER"),
            chat("b", at("2026-12-19T07:00:00Z"), title = "Release notes"),
        )
        val hit = ChatList.build(chats, "drawer", now, ZoneOffset.UTC)
        assertEquals(listOf("a"), hit.sections.flatMap { section -> section.chats.map { it.id } })
        assertTrue(!hit.showQuickChatsHeading)

        val miss = ChatList.build(chats, "socket", now, ZoneOffset.UTC)
        assertTrue(miss.sections.isEmpty())
        assertEquals(ChatList.NO_MATCH, miss.emptyMessage)
    }

    @Test
    fun anEmptyProjectExplainsHowToStart() {
        val model = ChatList.build(emptyList(), "", now, ZoneOffset.UTC)
        assertEquals(ChatList.EMPTY, model.emptyMessage)
        assertTrue(model.sections.isEmpty())
        assertTrue(model.showQuickChatsHeading)
    }

    @Test
    fun aBlankTitleFallsBackToAgentChat() {
        val entry = chat("a", now, title = "  ")
        assertEquals("Agent Chat", entry.titleOrFallback)
    }

    @Test
    fun timesFollowThePwaRules() {
        val today = at("2026-12-19T08:11:00Z")
        val yesterday = at("2026-12-18T15:04:00Z")
        val thisYear = at("2026-12-03T11:30:00Z")
        val older = at("2025-12-03T11:30:00Z")
        assertEquals(
            "8:11 AM",
            formatChatCreatedTime(today, now, ZoneOffset.UTC, Locale.US),
        )
        assertEquals(
            "Yesterday 3:04 PM",
            formatChatCreatedTime(yesterday, now, ZoneOffset.UTC, Locale.US),
        )
        assertEquals(
            "Dec 3",
            formatChatCreatedTime(thisYear, now, ZoneOffset.UTC, Locale.US),
        )
        assertEquals(
            "Dec 3, 2025",
            formatChatCreatedTime(older, now, ZoneOffset.UTC, Locale.US),
        )
        assertEquals("", formatChatCreatedTime(0L, now, ZoneOffset.UTC, Locale.US))
    }

    @Test
    fun theHeaderSubtitleNamesTheProjectSwitcher() {
        assertEquals("webapp-16bf · main, switch project", chatSubtitleLabel("webapp-16bf · main"))
    }
}
