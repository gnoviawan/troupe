package dev.usetroupe.android.feature.projects.shell

import org.junit.Assert.assertEquals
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

    private val placed = state().copy(canPlace = true, projects = listOf(ProjectEntry("p1", "webapp")))

    private fun ShellUiState.menu() = sheet as ShellSheet.ChatMenu

    private fun ShellUiState.rows() = chatMenuItems(menu(), this).map { it.label }

    @Test
    fun aHeldRowAndTheDotsInTheChatOpenTheSameMenu() {
        assertEquals(placed.reduce(ShellEvent.OpenChatMenu("open")).sheet, placed.reduce(ShellEvent.OpenChatMenu()).sheet)
        assertEquals("Imported", placed.reduce(ShellEvent.OpenChatMenu("older")).menu().title)
        assertNull("no chat on screen, no menu", placed.copy(chatOnScreen = null).reduce(ShellEvent.OpenChatMenu()).sheet)
    }

    @Test
    fun theMenuHasEveryRowInOrderAndMoreInPlace() {
        val opened = placed.reduce(ShellEvent.OpenChatMenu())
        assertEquals(listOf("Pin", "Rename", "Open files", "Open terminal here", "Archive", "More", "Delete chat"), opened.rows())
        assertEquals(
            listOf("Pin", "Rename", "Open files", "Open terminal here", "Archive", "Reload chat", "Copy chat ID", "Close chat", "Delete chat"),
            opened.reduce(ShellEvent.MoreOfChatMenu).rows(),
        )
    }

    @Test
    fun theMenuShowsOnlyWhatCanBeDone() {
        fun rows(state: ShellUiState, id: String = "open") = state.reduce(ShellEvent.OpenChatMenu(id)).reduce(ShellEvent.MoreOfChatMenu).rows()
        val changed = placed.copy(chats = placed.chats.map { it.copy(pinned = true, archived = true, unread = true) })
        assertEquals(
            "an archived chat is not pinned, as on the desktop",
            listOf("Rename", "Open files", "Open terminal here", "Unarchive", "Mark as read", "Reload chat", "Copy chat ID", "Close chat", "Delete chat"),
            rows(changed),
        )
        assertEquals("Unpin", rows(placed.copy(chats = placed.chats.map { it.copy(pinned = true) })).first())
        assertEquals("an idle chat of no project", listOf("Pin", "Archive", "Reload chat", "Copy chat ID", "Delete chat"), rows(placed, "older"))
        assertEquals(
            "a computer without a layout",
            listOf("Rename", "Open files", "Open terminal here", "Reload chat", "Copy chat ID", "Close chat", "Delete chat"),
            rows(placed.copy(canPlace = false)),
        )
        val watching = placed.copy(canPlace = false, canWrite = false, chats = placed.chats.map { it.copy(canRename = false, canDelete = false, unread = true) })
        assertEquals("a phone that may only look", listOf("Open files", "Open terminal here", "Reload chat", "Copy chat ID"), rows(watching))
        val starting = placed.copy(chatOnScreen = "start-1", chats = placed.chats.map { it.copy(open = false) })
        assertNull("a chat that is still starting has no menu", starting.reduce(ShellEvent.OpenChatMenu()).sheet)
    }

    @Test
    fun anArchiveClosesOnlyTheMenuOfItsOwnChat() {
        val menu = placed.reduce(ShellEvent.OpenChatMenu("open"))
        val scope = placed.reduce(ShellEvent.OpenScope())
        listOf<(String) -> ShellEvent>({ ShellEvent.SetArchived(it, true) }, { ShellEvent.UndoArchive(it, "h1") }).forEach { event ->
            assertNull(menu.reduce(event("open")).sheet)
            assertEquals("another chat's menu", menu.sheet, menu.reduce(event("older")).sheet)
            assertEquals("the header's sheet", ShellSheet.Scope(), scope.reduce(event("older")).sheet)
        }
    }

    @Test
    fun everyPickClosesTheMenu() {
        val opened = placed.reduce(ShellEvent.OpenChatMenu())
        listOf(
            ShellEvent.SetPinned("open", true),
            ShellEvent.SetArchived("open", true),
            ShellEvent.MarkChatRead("open"),
            ShellEvent.OpenFiles,
            ShellEvent.OpenTerminalHere,
            ShellEvent.ReloadChat,
            ShellEvent.CopyChatReference,
            ShellEvent.CloseChat,
        ).forEach { assertNull("$it", opened.reduce(it).sheet) }
    }

    @Test
    fun renameTakesThePlaceOfTheRowsAndLeavesNoMenuBehind() {
        val editing = placed.reduce(ShellEvent.OpenChatMenu()).reduce(ShellEvent.StartRenameChat)
        assertEquals("Review the shell", editing.menu().renameDraft)
        val typed = editing.reduce(ShellEvent.ChangeRenameDraft("New name"))
        assertEquals("New name", typed.menu().renameDraft)
        assertNull(typed.reduce(ShellEvent.CancelRenameChat).sheet)
        assertNull(typed.reduce(ShellEvent.CommitRenameChat).sheet)
    }

    @Test
    fun deleteAsksFirstAndTheConfirmClosesEitherWay() {
        val asking = state().reduce(ShellEvent.OpenChatMenu("open")).reduce(ShellEvent.RequestDeleteChat("open"))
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
    }
}
