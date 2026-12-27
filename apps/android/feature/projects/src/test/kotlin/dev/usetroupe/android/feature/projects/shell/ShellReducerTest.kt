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
    fun aPickSetsTheFilterAndClosesTheSheet() {
        val next = state().reduce(ShellEvent.OpenScope()).reduce(ShellEvent.SetFilter(ChatFilter.Project("p1")))
        assertEquals(ChatFilter.Project("p1"), next.filter)
        assertNull(next.sheet)
    }

    @Test
    fun aProjectsActionsAndItsRenameArePushedOnTheSheetAndBackLeavesOneAtATime() {
        val sheet = state().copy(projects = listOf(ProjectEntry("p1", "webapp"))).reduce(ShellEvent.OpenScope(Tab.Files))
        val actions = sheet.reduce(ShellEvent.OpenProjectActions("p1"))
        assertEquals(ShellSheet.Scope(Tab.Files, actionsFor = "p1"), actions.sheet)
        val renaming = actions.reduce(ShellEvent.StartRenameProject)
        assertEquals(ShellSheet.Scope(Tab.Files, actionsFor = "p1", renameDraft = "webapp"), renaming.sheet)
        val typed = renaming.reduce(ShellEvent.ChangeRenameDraft("web"))
        assertEquals(ShellSheet.Scope(Tab.Files, actionsFor = "p1", renameDraft = "web"), typed.sheet)
        assertNull(typed.reduce(ShellEvent.CommitRenameProject).sheet)
        assertEquals(actions.sheet, typed.reduce(ShellEvent.ScopeBack).sheet)
        assertEquals(ShellSheet.Scope(Tab.Files), actions.reduce(ShellEvent.ScopeBack).sheet)
        assertNull("back does nothing outside the sheet", state().reduce(ShellEvent.ScopeBack).sheet)
    }

    @Test
    fun aComputerOrTheGearClosesTheSheetAndAViewDoesNot() {
        val sheet = state().reduce(ShellEvent.OpenScope())
        assertNull(sheet.reduce(ShellEvent.OpenManageComputers).sheet)
        assertNull(sheet.reduce(ShellEvent.SelectHost("h2")).sheet)
        assertNull(sheet.reduce(ShellEvent.AddHost).sheet)
        val focus = sheet.reduce(ShellEvent.SetHomeView(HomeView.Focus))
        assertEquals(HomeView.Focus, focus.homeView)
        assertEquals(ShellSheet.Scope(), focus.sheet)
    }

    @Test
    fun goingOnInAProjectMovesTheFilterUnlessAllChatsShow() {
        fun filterAfter(filter: ChatFilter) = state().copy(filter = filter).reduce(ShellEvent.UseProject("p2")).filter
        assertEquals(ChatFilter.All, filterAfter(ChatFilter.All))
        assertEquals(ChatFilter.Project("p2"), filterAfter(ChatFilter.Project("p1")))
        assertEquals(ChatFilter.Project("p2"), filterAfter(ChatFilter.Quick))
    }

    @Test
    fun aRowsLongPressOpensItsActionsAndTheChatMenuAddsReload() {
        val row = state().reduce(ShellEvent.OpenChatActions("older")).sheet as ShellSheet.ChatActions
        assertEquals("Imported", row.title)
        assertFalse(row.canRename)
        assertFalse(row.onScreen)
        val menu = state().reduce(ShellEvent.OpenChatMenu).sheet as ShellSheet.ChatMenu
        assertEquals("open", menu.chatId)
        assertTrue(menu.isOpen)
        assertNull("no chat on screen, no menu", state().copy(chatOnScreen = null).reduce(ShellEvent.OpenChatMenu).sheet)
    }

    @Test
    fun theChatMenuRenamesInTheActionsSheetAndClosesOnAPick() {
        val opened = state().reduce(ShellEvent.OpenChatMenu)
        val renaming = opened.reduce(ShellEvent.StartRenameChat).sheet as ShellSheet.ChatActions
        assertTrue(renaming.renaming)
        assertTrue(renaming.onScreen)
        assertEquals(renaming.title, renaming.renameDraft)
        assertNull(opened.reduce(ShellEvent.OpenFiles).sheet)
        assertNull(opened.reduce(ShellEvent.OpenTerminalHere).sheet)
        assertNull(opened.reduce(ShellEvent.ReloadChat).sheet)
    }

    @Test
    fun theChatMenuShowsOnlyWhatTheClientCanDoAndDeleteIsLast() {
        val full = ShellSheet.ChatMenu("c", "T", canRename = true, canDelete = true, isOpen = true, hasProject = true)
        assertEquals(
            listOf("Rename", "Open terminal here", "Open files", "Reload chat", "Copy chat ID", "Close chat", "Delete chat"),
            chatMenuItems(full).map { it.label },
        )
        val viewOnly = full.copy(canRename = false, canDelete = false, isOpen = false, hasProject = false)
        assertEquals(listOf("Reload chat", "Copy chat ID"), chatMenuItems(viewOnly).map { it.label })
        assertTrue(chatMenuItems(full).last().destructive)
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
        assertEquals("Delete this chat?", asking.confirm?.title)
        assertEquals("Delete chat", asking.confirm?.confirmLabel)
        assertTrue(asking.confirm!!.message.endsWith("Files the agent changed stay."))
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
