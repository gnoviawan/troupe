package dev.usetroupe.android.feature.projects.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The shell's presentation state machine: which sheet opens, and what closing it leaves behind. */
class ShellReducerTest {
    private fun state() = ShellUiState(
        title = "Review the shell",
        chatOnScreen = "open",
        chats = listOf(
            HomeChat(id = "open", title = "Review the shell", projectId = "p1", projectName = "webapp", open = true),
            HomeChat(id = "older", title = "Imported", legacy = true, canRename = false),
        ),
    )

    private fun ShellUiState.reduce(event: ShellEvent) = ShellReducer.reduce(this, event)

    @Test
    fun aChipSetsTheFilterAndClosesTheProjectsSheet() {
        val next = state().reduce(ShellEvent.OpenProjects).reduce(ShellEvent.SetFilter(ChatFilter.Project("p1")))
        assertEquals(ChatFilter.Project("p1"), next.filter)
        assertNull(next.sheet)
    }

    @Test
    fun theProjectsSheetOpensItsActionsAndNoteAndBackLeavesThem() {
        val actions = state().reduce(ShellEvent.OpenProjects).reduce(ShellEvent.OpenProjectActions("p1"))
        assertEquals(ShellSheet.Projects(actionsFor = "p1"), actions.sheet)
        assertEquals(ShellSheet.Projects(), actions.reduce(ShellEvent.ProjectsBack).sheet)
        val note = state().reduce(ShellEvent.OpenProjects).reduce(ShellEvent.OpenAddProjectNote)
        assertEquals(ShellSheet.Projects(addNote = true), note.sheet)
        assertEquals("back does nothing outside the projects sheet", null, state().reduce(ShellEvent.ProjectsBack).sheet)
    }

    @Test
    fun theComputerChipOpensTheSwitchSheetAndManageReplacesIt() {
        val sheet = state().reduce(ShellEvent.OpenComputers)
        assertEquals(ShellSheet.Computers, sheet.sheet)
        assertEquals(ShellSheet.ManageComputers, sheet.reduce(ShellEvent.OpenManageComputers).sheet)
        assertNull(sheet.reduce(ShellEvent.SelectHost("h2")).sheet)
        assertNull(sheet.reduce(ShellEvent.AddHost).sheet)
    }

    @Test
    fun aRowsLongPressOpensItsActionsAndTheChatMenuAddsReload() {
        val row = state().reduce(ShellEvent.OpenChatActions("older")).sheet as ShellSheet.ChatActions
        assertEquals("Imported", row.title)
        assertFalse(row.canRename)
        assertFalse(row.onScreen)
        val menu = state().reduce(ShellEvent.OpenChatMenu).sheet as ShellSheet.ChatActions
        assertEquals("open", menu.chatId)
        assertTrue(menu.isOpen)
        assertTrue(menu.onScreen)
        assertNull("no chat on screen, no menu", state().copy(chatOnScreen = null).reduce(ShellEvent.OpenChatMenu).sheet)
    }

    @Test
    fun renameEditsTheDraftAndEndsOnCommitOrCancel() {
        val editing = state().reduce(ShellEvent.OpenChatActions("open")).reduce(ShellEvent.StartRenameChat)
        val sheet = editing.sheet as ShellSheet.ChatActions
        assertTrue(sheet.renaming)
        assertEquals("Review the shell", sheet.renameDraft)
        val typed = editing.reduce(ShellEvent.ChangeRenameDraft("New name"))
        assertEquals("New name", (typed.sheet as ShellSheet.ChatActions).renameDraft)
        assertFalse((typed.reduce(ShellEvent.CancelRenameChat).sheet as ShellSheet.ChatActions).renaming)
    }

    @Test
    fun deleteAsksFirstAndTheConfirmClosesEitherWay() {
        val asking = state().reduce(ShellEvent.OpenChatActions("open")).reduce(ShellEvent.RequestDeleteChat("open"))
        assertNull(asking.sheet)
        assertEquals("Delete “Review the shell”? This action cannot be undone.", asking.confirm?.message)
        assertNull(asking.reduce(ShellEvent.CancelDeleteChat).confirm)
        assertNull(asking.reduce(ShellEvent.ConfirmDeleteChat).confirm)
    }

    @Test
    fun openingAChatAnnouncesItsTitle() {
        val next = state().reduce(ShellEvent.SelectChat("open"))
        assertEquals("Review the shell", next.announcement)
        assertEquals("Chat closed", state().reduce(ShellEvent.CloseChat).announcement)
    }

    @Test
    fun searchStartsEmptyAndTracksTheQuery() {
        val searching = state().copy(search = "old").reduce(ShellEvent.OpenSearch)
        assertEquals("", searching.search)
        assertEquals("log", searching.reduce(ShellEvent.SetSearch("log")).search)
    }
}
