package dev.usetroupe.android.feature.projects.shell

import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The shell's presentation state machine: which overlay opens, and what closing it leaves behind. */
class ShellReducerTest {
    private val now = Instant.parse("2026-12-19T09:00:00Z").toEpochMilli()

    private fun state() = ShellUiState(
        title = "Agent Chat",
        subtitle = "webapp-16bf · main",
        project = ProjectEntry(id = "p1", name = "webapp-16bf", detail = "main · Local"),
        chats = listOf(
            ChatEntry(id = "open", title = "Review the shell", createdAt = now, open = true),
            ChatEntry(id = "quick", title = "Quick chat", createdAt = now, quick = true),
        ),
        nowMs = now,
    )

    private fun ShellUiState.reduce(event: ShellEvent) = ShellReducer.reduce(this, event)

    @Test
    fun theMenuOpensTheDrawerAndClearsItsSearch() {
        val opened = state().copy(search = "old").reduce(ShellEvent.OpenDrawer)
        assertTrue(opened.drawerOpen)
        assertEquals("", opened.search)
    }

    @Test
    fun theProjectRowHandsOffToTheProjectsSheet() {
        val next = state().reduce(ShellEvent.OpenDrawer).reduce(ShellEvent.OpenProjectSwitcher)
        assertFalse(next.drawerOpen)
        assertEquals(ShellSheet.Projects, next.sheet)
    }

    @Test
    fun rowActionsStayOverTheDrawer() {
        val next = state().reduce(ShellEvent.OpenDrawer).reduce(ShellEvent.OpenChatActions("open"))
        assertTrue(next.drawerOpen)
        val sheet = next.sheet as ShellSheet.ChatActions
        assertEquals("Review the shell", sheet.title)
        assertTrue(sheet.isOpen)
    }

    @Test
    fun renameStartsFromTheCurrentTitleAndCommitKeepsTheSheet() {
        val renaming = state()
            .reduce(ShellEvent.OpenChatActions("quick"))
            .reduce(ShellEvent.StartRenameChat)
        val sheet = renaming.sheet as ShellSheet.ChatActions
        assertTrue(sheet.renaming)
        assertEquals("Quick chat", sheet.renameDraft)

        val typed = renaming.reduce(ShellEvent.ChangeRenameDraft("Quick chat 2"))
        assertEquals("Quick chat 2", (typed.sheet as ShellSheet.ChatActions).renameDraft)

        val committed = typed.reduce(ShellEvent.CommitRenameChat)
        assertFalse((committed.sheet as ShellSheet.ChatActions).renaming)
    }

    @Test
    fun deleteClosesTheActionsAndAsksWithThePwaCopy() {
        val next = state()
            .reduce(ShellEvent.OpenChatActions("quick"))
            .reduce(ShellEvent.RequestDeleteChat("quick"))
        assertNull(next.sheet)
        val confirm = next.confirm
        assertEquals("Delete chat", confirm?.title)
        assertEquals("Delete \u201CQuick chat\u201D? This action cannot be undone.", confirm?.message)
        assertEquals("quick", confirm?.chatId)
    }

    @Test
    fun confirmingLeavesTheDrawerOpenForTheNextRow() {
        val next = state()
            .reduce(ShellEvent.OpenDrawer)
            .reduce(ShellEvent.RequestDeleteChat("quick"))
            .reduce(ShellEvent.ConfirmDeleteChat)
        assertNull(next.confirm)
        assertTrue(next.drawerOpen)
    }

    @Test
    fun selectingAChatClosesTheDrawerAndAnnouncesIt() {
        val next = state().reduce(ShellEvent.OpenDrawer).reduce(ShellEvent.SelectChat("open"))
        assertFalse(next.drawerOpen)
        assertNull(next.sheet)
        assertEquals("Review the shell", next.announcement)
    }

    @Test
    fun closingAChatFromTheMoreSheetReturnsToThePane() {
        val next = state().copy(chatOnScreen = true)
            .reduce(ShellEvent.OpenMoreSheet)
            .reduce(ShellEvent.CloseChat)
        assertFalse(next.drawerOpen)
        assertNull(next.sheet)
        assertEquals("Chat closed", next.announcement)
    }

    @Test
    fun settingsAndProjectHandOffsCloseEveryOverlay() {
        for (event in listOf(ShellEvent.OpenSettings, ShellEvent.OpenProjectSettings, ShellEvent.AddProject)) {
            val next = state().reduce(ShellEvent.OpenDrawer).reduce(event)
            assertFalse("$event left the drawer open", next.drawerOpen)
            assertNull(next.sheet)
        }
    }

    @Test
    fun theHostRowOpensThePickerOverTheDrawer() {
        val next = state().reduce(ShellEvent.OpenDrawer).reduce(ShellEvent.OpenHostSwitcher)
        assertTrue(next.drawerOpen)
        assertEquals(ShellSheet.Hosts, next.sheet)
        val switched = next.reduce(ShellEvent.SelectHost("h2"))
        assertFalse(switched.drawerOpen)
        assertNull(switched.sheet)
    }

    @Test
    fun thePickerOpensTheDrawerItHangsFrom() {
        val next = state().reduce(ShellEvent.OpenHostSwitcher)
        assertTrue(next.drawerOpen)
        assertEquals(ShellSheet.Hosts, next.sheet)
    }
}
