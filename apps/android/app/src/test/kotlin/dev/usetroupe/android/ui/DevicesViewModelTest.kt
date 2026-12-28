package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DeviceAsk
import dev.usetroupe.android.core.data.domain.DeviceResult
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.fakes.FakeDevices
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.hosts.DeviceConfirm
import dev.usetroupe.android.feature.hosts.DeviceMay
import dev.usetroupe.android.feature.hosts.DevicesBody
import dev.usetroupe.android.feature.hosts.DevicesCopy
import dev.usetroupe.android.feature.hosts.DevicesEvent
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

@OptIn(ExperimentalCoroutinesApi::class)
class DevicesViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val phone = device("phone", "Pixel 9", DeviceAccess.FullControl)
    private val laptop = device("laptop", "Chrome on Laptop", DeviceAccess.FullControl)
    private val tablet = device("tablet", "Tablet", DeviceAccess.ViewOnly)
    private val firefox = device("new", "Firefox on Linux", DeviceAccess.ViewOnly).copy(ask = DeviceAsk.Connect, code = "482913")

    private val devices = FakeDevices(phone, laptop, tablet, firefox)
    private val workspace = FakeWorkspace().also { it.devices = devices }
    private val sessions = FakeSessions(workspace, LinkState.Connected(write = true, deviceId = "phone"))
    private val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")))
    private val nav = mutableListOf<DevicesNav>()

    private fun device(id: String, name: String, access: DeviceAccess) =
        ComputerDevice(DeviceId(id), name, "", lastSeen = Fixtures.NOW - 7_200_000, access = access)

    private fun TestScope.model(): DevicesViewModel {
        val vm = DevicesViewModel(sessions, hosts, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.nav.collect { nav += it } }
        runCurrent()
        return vm
    }

    private fun DevicesViewModel.ready() = state.value.body as DevicesBody.Ready

    private fun TestScope.send(vm: DevicesViewModel, vararg events: DevicesEvent) = events.forEach {
        vm.onEvent(it)
        runCurrent()
    }

    @Test
    fun aNewDeviceWaitsWithItsCodeAndViewOnlyPicked() = runTest(main.dispatcher) {
        val vm = model()
        val ask = vm.ready().asks.single()
        assertEquals("Firefox on Linux", ask.name)
        assertEquals("482913", ask.code)
        assertEquals(DeviceMay.ViewOnly, ask.may)
        assertEquals("Studio", vm.state.value.computer)
        assertEquals("this phone is first", listOf("phone", "laptop", "tablet"), vm.ready().devices.map { it.id })
        assertEquals(listOf(true, false, false), vm.ready().devices.map { it.thisPhone })
    }

    @Test
    fun approveOnlyAsksAndTheSecondYesSendsWhatWasRead() = runTest(main.dispatcher) {
        val vm = model()
        send(vm, DevicesEvent.Approve("new"))
        assertEquals("one tap approves nothing", emptyList<String>(), devices.calls)
        val confirm = vm.state.value.confirm as DeviceConfirm.LetIn
        assertEquals("482913", confirm.code)
        // The device asks again while the question is open: the yes is for the code on it.
        devices.show(phone, firefox.copy(code = "111222"))
        runCurrent()
        send(vm, DevicesEvent.Confirm)
        assertEquals(listOf("approve new 482913 view-only"), devices.calls)
        assertNull(vm.state.value.confirm)
    }

    @Test
    fun makeChangesIsSentOnlyWhenPicked() = runTest(main.dispatcher) {
        val vm = model()
        send(vm, DevicesEvent.PickMay("new", DeviceMay.MakeChanges), DevicesEvent.Approve("new"), DevicesEvent.Confirm)
        assertEquals(listOf("approve new 482913 full-control"), devices.calls)
    }

    @Test
    fun aNewCodeStartsTheAnswerOverWithViewOnly() = runTest(main.dispatcher) {
        val vm = model()
        send(vm, DevicesEvent.PickMay("new", DeviceMay.MakeChanges))
        devices.show(phone, firefox.copy(code = "111222"))
        runCurrent()
        assertEquals(DeviceMay.ViewOnly, vm.ready().asks.single().may)
    }

    @Test
    fun aCodeThisPhoneMissedIsTyped() = runTest(main.dispatcher) {
        devices.show(phone, firefox.copy(code = null))
        val vm = model()
        send(vm, DevicesEvent.Approve("new"))
        assertNull("no code, no question", vm.state.value.confirm)
        send(vm, DevicesEvent.TypeCode("new", "482 9134"))
        assertEquals("482913", vm.ready().asks.single().typed)
        devices.result = DeviceResult.WrongCode
        send(vm, DevicesEvent.Approve("new"), DevicesEvent.Confirm)
        assertEquals(listOf("approve new 482913 view-only"), devices.calls)
        val ask = vm.ready().asks.single()
        assertTrue(ask.wrongCode)
        assertEquals("", ask.typed)
    }

    @Test
    fun aRequestToMakeChangesIsAnsweredWithMakeChanges() = runTest(main.dispatcher) {
        devices.show(phone, tablet.copy(ask = DeviceAsk.MakeChanges, code = "482913"))
        val vm = model()
        assertTrue(vm.ready().asks.single().wantsChanges)
        send(vm, DevicesEvent.Approve("tablet"))
        assertEquals(emptyList<String>(), devices.calls)
        send(vm, DevicesEvent.Confirm, DevicesEvent.Reject("tablet"))
        assertEquals(listOf("approve tablet 482913 full-control", "reject tablet"), devices.calls)
    }

    @Test
    fun aSecondTapWhileTheComputerAnswersSendsNothing() = runTest(main.dispatcher) {
        val vm = model()
        devices.gate = CompletableDeferred()
        send(vm, DevicesEvent.Reject("new"), DevicesEvent.Reject("new"), DevicesEvent.Approve("new"))
        assertEquals(listOf("reject new"), devices.calls)
        assertNull(vm.state.value.confirm)
    }

    @Test
    fun anotherDeviceIsLoweredAtOnceAndRaisedAfterAQuestion() = runTest(main.dispatcher) {
        val vm = model()
        send(vm, DevicesEvent.Open("laptop"), DevicesEvent.SetMay(DeviceMay.ViewOnly))
        assertEquals(listOf("access laptop view-only"), devices.calls)
        assertNull("the sheet closes", vm.state.value.opened)

        send(vm, DevicesEvent.Open("tablet"), DevicesEvent.SetMay(DeviceMay.MakeChanges))
        assertEquals(1, devices.calls.size)
        assertTrue(vm.state.value.confirm is DeviceConfirm.Raise)
        send(vm, DevicesEvent.Confirm)
        assertEquals("access tablet full-control", devices.calls.last())
    }

    @Test
    fun thisPhoneIsLoweredAndRemovedOnlyAfterAQuestion() = runTest(main.dispatcher) {
        val vm = model()
        send(vm, DevicesEvent.Open("phone"), DevicesEvent.SetMay(DeviceMay.ViewOnly))
        assertTrue(vm.state.value.confirm is DeviceConfirm.LowerThisPhone)
        send(vm, DevicesEvent.DismissConfirm, DevicesEvent.Remove)
        assertTrue((vm.state.value.confirm as DeviceConfirm.Remove).device.thisPhone)
        assertEquals(emptyList<String>(), devices.calls)

        send(vm, DevicesEvent.Confirm)
        assertEquals(listOf("remove phone"), devices.calls)
        assertEquals("the computer is closed to it", listOf(DevicesNav.Left), nav)
        assertEquals("its notifications end", listOf(Fixtures.HOST_A), hosts.left)
    }

    @Test
    fun aRemovalTheComputerRefusedKeepsItsNotifications() = runTest(main.dispatcher) {
        val vm = model()
        devices.result = DeviceResult.Failed(null)
        send(vm, DevicesEvent.Open("phone"), DevicesEvent.Remove, DevicesEvent.Confirm)
        assertEquals(emptyList<String>(), hosts.left)
        assertEquals(emptyList<DevicesNav>(), nav)
    }

    @Test
    fun removingAnotherDeviceStaysOnThePage() = runTest(main.dispatcher) {
        val vm = model()
        send(vm, DevicesEvent.Open("tablet"), DevicesEvent.Remove, DevicesEvent.Confirm)
        assertEquals(listOf("remove tablet"), devices.calls)
        assertEquals(emptyList<String>(), hosts.left)
        assertEquals(emptyList<DevicesNav>(), nav)
    }

    @Test
    fun aRefusedChangeSaysWhyAndKeepsTheSheet() = runTest(main.dispatcher) {
        val vm = model()
        devices.result = DeviceResult.Failed(null)
        send(vm, DevicesEvent.Open("laptop"), DevicesEvent.SetMay(DeviceMay.ViewOnly))
        assertEquals(DevicesCopy.NOT_ANSWERED, vm.state.value.error)
        assertEquals("laptop", vm.state.value.opened?.id)
    }

    @Test
    fun aQuestionDoesNotFollowToAnotherComputer() = runTest(main.dispatcher) {
        val vm = model()
        send(vm, DevicesEvent.Open("tablet"), DevicesEvent.Remove)
        val other = FakeDevices(tablet)
        sessions.workspace.value = FakeWorkspace(Fixtures.HOST_B).also { it.devices = other }
        runCurrent()
        assertNull(vm.state.value.confirm)
        send(vm, DevicesEvent.Confirm)
        assertEquals(emptyList<String>(), devices.calls + other.calls)
    }

    @Test
    fun aLateAnswerStaysWithTheComputerItWasAskedOf() = runTest(main.dispatcher) {
        val other = FakeDevices(phone, tablet)
        val away = FakeWorkspace(Fixtures.HOST_B).also { it.devices = other }
        sessions.links.value += Fixtures.HOST_B to LinkState.Connected(write = true, deviceId = "phone")
        val asks = listOf(
            listOf(DevicesEvent.Open("laptop"), DevicesEvent.SetMay(DeviceMay.ViewOnly)) to DeviceResult.Failed(null),
            listOf(DevicesEvent.Reject("new")) to DeviceResult.Failed(null),
            listOf(DevicesEvent.Open("phone"), DevicesEvent.Remove, DevicesEvent.Confirm) to DeviceResult.Done,
        )
        val vm = model()
        for ((events, result) in asks) {
            val gate = CompletableDeferred<Unit>()
            devices.gate = gate
            devices.result = result
            send(vm, *events.toTypedArray())
            sessions.workspace.value = away
            runCurrent()
            send(vm, DevicesEvent.Open("tablet"))
            gate.complete(Unit)
            runCurrent()
            assertNull("${events.last()}: no error on the other computer", vm.state.value.error)
            assertEquals("${events.last()}: its sheet stays open", "tablet", vm.state.value.opened?.id)
            assertFalse(vm.state.value.busy)
            sessions.workspace.value = workspace
            runCurrent()
        }
        assertEquals("nobody is sent away from the other computer", emptyList<DevicesNav>(), nav)
        assertEquals("only the one that took it goes quiet", listOf(Fixtures.HOST_A), hosts.left)
    }

    @Test
    fun aComputerThatIsTooOldToChangeAccessSaysSoAndTheRowsStayOff() = runTest(main.dispatcher) {
        val update = "Update Troupe on Studio to change this from here."
        val vm = model()
        devices.result = DeviceResult.TooOld
        send(vm, DevicesEvent.Open("tablet"), DevicesEvent.SetMay(DeviceMay.MakeChanges), DevicesEvent.Confirm)
        assertEquals(update, vm.state.value.error)
        assertEquals(update, vm.state.value.accessLocked)
        send(vm, DevicesEvent.CloseDevice, DevicesEvent.Open("laptop"))
        assertNull(vm.state.value.error)
        assertEquals("still off for the next device", update, vm.state.value.accessLocked)

        sessions.setLink(LinkState.Reconnecting(1))
        runCurrent()
        sessions.setLink(LinkState.Connected(write = true, deviceId = "phone"))
        runCurrent()
        assertNull("it may be updated by now", vm.state.value.accessLocked)
    }

    @Test
    fun whoCameInIsSaidUntilThePageIsLeft() = runTest(main.dispatcher) {
        val vm = model()
        vm.cameIn("Firefox on Linux")
        vm.refresh()
        runCurrent()
        assertEquals("Firefox on Linux", vm.state.value.cameIn)
        vm.left()
        runCurrent()
        assertNull(vm.state.value.cameIn)
    }

    @Test
    fun anOldErrorIsGoneWhenThePageOpensAgain() = runTest(main.dispatcher) {
        val vm = model()
        devices.result = DeviceResult.Gone
        send(vm, DevicesEvent.Reject("new"))
        assertEquals(DevicesCopy.GONE, vm.state.value.error)
        vm.refresh()
        runCurrent()
        assertNull(vm.state.value.error)
    }

    @Test
    fun aPhoneThatMayOnlyLookGetsWordsAndNoList() = runTest(main.dispatcher) {
        devices.state.value = DevicesState.NotAllowed
        val vm = model()
        assertEquals(DevicesBody.Note(DevicesCopy.NOT_ALLOWED), vm.state.value.body)
        devices.state.value = DevicesState.Unsupported
        runCurrent()
        assertEquals(DevicesBody.Note(DevicesCopy.UNSUPPORTED), vm.state.value.body)
    }

    @Test
    fun aComputerThatIsViewOnlyForAllOffersNoChanges() = runTest(main.dispatcher) {
        sessions.setLink(LinkState.Connected(write = false, deviceId = "phone"))
        assertFalse(model().state.value.changesAllowed)
    }

    @Test
    fun offlineThisPhoneIsStillKnownAndNothingCanBeSent() = runTest(main.dispatcher) {
        val vm = model()
        sessions.setLink(LinkState.Reconnecting(1))
        runCurrent()
        assertTrue(vm.state.value.busy)
        assertTrue(vm.ready().devices.first().thisPhone)
        send(vm, DevicesEvent.Approve("new"), DevicesEvent.Reject("new"))
        assertEquals(emptyList<String>(), devices.calls)
        assertNull(vm.state.value.confirm)
    }

    @Test
    fun aDeviceCannotPassForThisPhone() = runTest(main.dispatcher) {
        devices.show(phone, laptop.copy(name = "this phone"), tablet.copy(name = ""))
        val names = model().ready().devices.map { it.name }
        assertEquals(listOf("Pixel 9", "\"this phone\"", "A device without a name"), names)
    }
}
