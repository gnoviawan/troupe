package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ChatActivity
import dev.usetroupe.android.core.data.domain.CloseResult
import dev.usetroupe.android.core.data.domain.PlaceResult
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellSheet
import dev.usetroupe.android.feature.projects.shell.chatMenuItems
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** What the rows of a chat's menu, a swiped row and the header's count do to the chat, the page and the notice. */
@OptIn(ExperimentalCoroutinesApi::class)
class ChatMenuViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val ws = FakeWorkspace()
    private val sessions = FakeSessions(ws)
    private val place = InMemoryLastPlaceStore(LastPlace(hostId = Fixtures.HOST_A, chatId = "c2"))
    private val navs = mutableListOf<ShellNav>()

    private fun TestScope.shell(chatOnScreen: String? = null): ShellViewModel {
        val vm = ShellViewModel(sessions, FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"))), place, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.setChatOnScreen(chatOnScreen)
        runCurrent()
        return vm
    }

    private fun TestScope.send(vm: ShellViewModel, vararg events: ShellEvent) = events.forEach {
        vm.onEvent(it)
        runCurrent()
    }

    private fun ShellViewModel.rows() = chatMenuItems(state.value.sheet as ShellSheet.ChatMenu, state.value).map { it.label }

    private fun ShellViewModel.said() = state.value.toast?.message

    private fun ShellViewModel.archived(id: String) = state.value.chats.first { it.id == id }.archived

    @Test
    fun anArchivedChatOnScreenGoesBackToHomeAndUndoBringsItBack() = runTest(main.dispatcher) {
        val vm = shell(chatOnScreen = "c2")
        send(vm, ShellEvent.OpenChatMenu(), ShellEvent.SetArchived("c2", true))
        assertEquals(listOf<ShellNav>(ShellNav.CloseChat), navs)
        assertTrue(vm.archived("c2"))
        assertEquals("Archived", vm.said())
        assertNull("a relaunch does not open it", place.load().chatId)

        val undo = vm.state.value.toast!!.undo!!
        assertEquals(ShellEvent.UndoArchive("c2", Fixtures.HOST_A), undo)
        send(vm, ShellEvent.DismissToast, undo)
        assertFalse(vm.archived("c2"))
        assertEquals(listOf("c2" to true, "c2" to false), ws.archives)
        assertNull(vm.said())
    }

    @Test
    fun aRowSwipedAwayOnHomeLeavesTheOtherPagesAlone() = runTest(main.dispatcher) {
        val vm = shell()
        send(vm, ShellEvent.SetArchived("c3", true))
        assertEquals(emptyList<ShellNav>(), navs)
        assertEquals("c2", place.load().chatId)
        assertEquals("Archived", vm.said())
    }

    @Test
    fun undoOnAnotherComputerDoesNothing() = runTest(main.dispatcher) {
        val vm = shell()
        send(vm, ShellEvent.SetArchived("c3", true))
        val undo = vm.state.value.toast!!.undo!!
        val laptop = FakeWorkspace(hostId = Fixtures.HOST_B)
        sessions.links.value = sessions.links.value + (laptop.hostId to LinkState.Connected(write = true))
        sessions.activeHostId.value = laptop.hostId
        sessions.workspace.value = laptop
        runCurrent()
        assertNull("the notice was about the other one", vm.said())
        send(vm, undo)
        assertEquals(emptyList<Pair<String, Boolean>>(), laptop.archives)
        assertEquals(listOf("c3" to true), ws.archives)
    }

    @Test
    fun undoWhileTheArchiveIsStillBeingWrittenBringsTheChatBack() = runTest(main.dispatcher) {
        ws.archiveGate = CompletableDeferred()
        val vm = shell()
        send(vm, ShellEvent.SetArchived("c3", true))
        val undo = vm.state.value.toast!!.undo!!
        send(vm, ShellEvent.DismissToast, undo)
        ws.archiveGate!!.complete(Unit)
        runCurrent()
        assertEquals("in the order of the taps", listOf("c3" to true, "c3" to false), ws.archives)
        assertFalse(vm.archived("c3"))
        assertNull(vm.said())
    }

    @Test
    fun undoAfterASecondSwipeMeansItsOwnChat() = runTest(main.dispatcher) {
        val vm = shell()
        send(vm, ShellEvent.SetArchived("c3", true))
        val first = vm.state.value.toast!!.undo!!
        send(vm, ShellEvent.SetArchived("c4", true))
        assertEquals(ShellEvent.UndoArchive("c4", Fixtures.HOST_A), vm.state.value.toast!!.undo)
        // The tap that was already on its way when the second row left.
        send(vm, first)
        assertFalse(vm.archived("c3"))
        assertTrue(vm.archived("c4"))
    }

    @Test
    fun aChatThatIsStillStartingIsNotSaidToBeClosed() = runTest(main.dispatcher) {
        val vm = shell(chatOnScreen = "new:1")
        send(vm, ShellEvent.OpenChatMenu())
        assertNull(vm.state.value.sheet)
        send(vm, ShellEvent.CloseChat)
        assertNull(vm.said())
        assertTrue(ws.closes.isEmpty() && navs.isEmpty())
    }

    @Test
    fun theMenuGoesWithAChatThatAnotherDeviceDeletes() = runTest(main.dispatcher) {
        val vm = shell()
        send(vm, ShellEvent.OpenChatMenu("c3"))
        ws.chats.value = ws.chats.value.filterNot { it.id.value == "c3" }
        runCurrent()
        assertNull(vm.state.value.sheet)
    }

    @Test
    fun theComputersNoTakesTheNoticeAndItsUndoBack() = runTest(main.dispatcher) {
        val vm = shell()
        fun after(result: PlaceResult): Pair<String?, ShellEvent?> {
            ws.placeResult = result
            send(vm, ShellEvent.SetArchived("c3", true))
            return vm.said() to vm.state.value.toast?.undo
        }
        assertEquals("Could not archive the chat. Try again." to null, after(PlaceResult.Failed("STORE_CAS_FAILED", null)))
        assertEquals("This phone can only look at this computer." to null, after(PlaceResult.NotAllowed))
        assertEquals("Open Troupe on the computer once. Then Pin and Archive work here." to null, after(PlaceResult.NoLayoutYet))
        assertTrue(vm.state.value.toast!!.error)
        send(vm, ShellEvent.SetPinned("c3", true))
        assertEquals("Open Troupe on the computer once. Then Pin and Archive work here.", vm.said())
        ws.placeResult = PlaceResult.Failed(null, null)
        send(vm, ShellEvent.SetPinned("c3", true))
        assertEquals("Could not pin the chat. Try again.", vm.said())
    }

    @Test
    fun aLayoutThisAppCannotReadOffersNoPinAndNoArchive() = runTest(main.dispatcher) {
        val vm = shell(chatOnScreen = "c2")
        assertTrue(vm.state.value.canPlace)
        ws.newerLayout.value = true
        runCurrent()
        assertFalse(vm.state.value.canPlace)
        send(vm, ShellEvent.OpenChatMenu())
        assertEquals(listOf("Rename", "Open files", "Open terminal here", "More", "Delete chat"), vm.rows())
    }

    @Test
    fun withoutALayoutTheMenuHasNoPinAndAnArchiveSaysNothingBeforeTheAnswer() = runTest(main.dispatcher) {
        ws.noLayoutYet.value = true
        ws.placeResult = PlaceResult.NoLayoutYet
        ws.archiveGate = CompletableDeferred()
        val vm = shell(chatOnScreen = "c2")
        assertFalse(vm.state.value.canPlace)
        send(vm, ShellEvent.OpenChatMenu())
        assertEquals(listOf("Rename", "Open files", "Open terminal here", "More", "Delete chat"), vm.rows())
        send(vm, ShellEvent.SetArchived("c2", true))
        assertNull(vm.said())
        ws.archiveGate!!.complete(Unit)
        runCurrent()
        assertEquals("Open Troupe on the computer once. Then Pin and Archive work here.", vm.said())
        assertEquals("the chat stays open", emptyList<ShellNav>(), navs)
    }

    @Test
    fun withNoConnectionNothingIsAsked() = runTest(main.dispatcher) {
        sessions.links.value = mapOf(Fixtures.HOST_A to LinkState.Reconnecting(attempt = 2))
        val vm = shell()
        send(vm, ShellEvent.SetArchived("c3", true))
        assertEquals("Could not archive the chat. Try again.", vm.said())
        send(vm, ShellEvent.SetPinned("c3", false))
        assertEquals("Could not unpin the chat. Try again.", vm.said())
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.CloseChat)
        assertEquals("Could not close that chat. Try again.", vm.said())
        assertTrue(ws.archives.isEmpty() && ws.pins.isEmpty() && ws.closes.isEmpty())
    }

    @Test
    fun pinAndMarkAsReadGoToTheComputer() = runTest(main.dispatcher) {
        val vm = shell()
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.SetPinned("c3", true), ShellEvent.MarkChatRead("c4"))
        assertEquals(listOf("c3" to true), ws.pins)
        assertEquals(listOf("c4"), ws.read)
        send(vm, ShellEvent.OpenChatMenu("c3"))
        assertEquals("Unpin", vm.rows().first())
        assertNull(vm.said())
    }

    @Test
    fun closeIsOfferedForAChatWithAnAgentAndTakesOnlyItsOwnPage() = runTest(main.dispatcher) {
        ws.live("c3")
        val vm = shell()
        fun offers(id: String): Boolean {
            send(vm, ShellEvent.OpenChatMenu(id), ShellEvent.MoreOfChatMenu)
            return "Close chat" in vm.rows()
        }
        assertTrue("it works", offers("c1"))
        assertFalse("nothing to stop", offers("c2"))
        assertTrue("it rests on a live agent", offers("c3"))
        send(vm, ShellEvent.CloseChat)
        assertEquals(listOf("c3"), ws.closes)
        assertEquals("Chat closed", vm.said())
        assertEquals(emptyList<ShellNav>(), navs)

        ws.promptFlow("c3").value = PromptState(running = true, queued = listOf(QueuedPrompt("q1", "first", 0), QueuedPrompt("q2", "second", 0)))
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.CloseChat)
        assertEquals("Chat closed. Its 2 waiting messages are kept.", vm.said())

        ws.closeResult = CloseResult.Failed("unsupported", "agent does not support session/close")
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.CloseChat)
        assertEquals("the computer let go of it", "Chat closed", vm.said())
        ws.closeResult = CloseResult.Failed(null, null)
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.CloseChat)
        assertEquals("Could not close that chat. Try again.", vm.said())
    }

    @Test
    fun aChatThatMovesOrRestartsIsNeitherClosedNorDeleted() = runTest(main.dispatcher) {
        val vm = shell(chatOnScreen = "c2")
        // It began after the menu and the question were open.
        send(vm, ShellEvent.OpenChatMenu())
        ws.movingChats.value = mapOf(SessionId("c2") to AccountId("acc-2"))
        runCurrent()
        send(vm, ShellEvent.CloseChat)
        assertEquals("This chat is moving to another account.", vm.said())
        ws.movingChats.value = emptyMap()
        ws.restartingChats.value = setOf(SessionId("c2"))
        runCurrent()
        send(vm, ShellEvent.RequestDeleteChat("c2"), ShellEvent.ConfirmDeleteChat)
        assertEquals("This chat is restarting.", vm.said())
        assertTrue(ws.closes.isEmpty() && ws.deletes.isEmpty() && navs.isEmpty())

        ws.restartingChats.value = emptySet()
        runCurrent()
        send(vm, ShellEvent.RequestDeleteChat("c2"), ShellEvent.ConfirmDeleteChat)
        assertEquals(listOf("c2"), ws.deletes)
        assertEquals("Chat deleted", vm.said())
    }

    @Test
    fun theMenuOfARowIsAboutThatChatAndNotTheOneOnScreen() = runTest(main.dispatcher) {
        val vm = shell()
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.CopyChatReference)
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.ReloadChat)
        assertEquals(listOf(ShellNav.Copy("c3"), ShellNav.OpenChat("c3"), ShellNav.ReloadChat), navs)
        navs.clear()
        send(vm, ShellEvent.OpenChatMenu("c3"), ShellEvent.OpenFiles)
        assertEquals("p-api", vm.state.value.project?.id)
        assertEquals(listOf<ShellNav>(ShellNav.OpenFiles), navs)
    }

    @Test
    fun theHeadersCountGoesThroughTheWaitingChatsInHomesOrder() = runTest(main.dispatcher) {
        ws.chats.value = Fixtures.chats.map { if (it.id.value == "c1") it else it.copy(needsYou = true) }
        assertEquals(ChatActivity.NeedsYou, ws.chats.value.first { it.id.value == "c2" }.activity)
        val vm = shell()
        fun next(from: String): Pair<Int, String?> {
            vm.setChatOnScreen(from)
            runCurrent()
            return vm.state.value.attentionCount to vm.state.value.nextWaiting
        }
        assertEquals("one that does not wait itself", 3 to "c4", next("c1"))
        assertEquals(2 to "c2", next("c4"))
        assertEquals(2 to "c3", next("c2"))
        assertEquals("the last one goes on at the top", 2 to "c4", next("c3"))
        ws.chats.value = Fixtures.chats
        assertEquals(0 to null, next("c1"))
    }
}
