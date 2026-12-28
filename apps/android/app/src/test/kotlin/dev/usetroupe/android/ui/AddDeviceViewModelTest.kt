package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DeviceAsk
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.data.domain.PairingResult
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.fakes.FakeDevices
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.feature.hosts.AddDeviceStage
import dev.usetroupe.android.feature.hosts.DevicesCopy
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class AddDeviceViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private fun asking(id: String) = ComputerDevice(DeviceId(id), id, "", 1, DeviceAccess.ViewOnly, ask = DeviceAsk.Connect)

    private val devices = FakeDevices(asking("old"))
    private val arrivals = mutableListOf<AddDeviceViewModel.Arrival>()

    /** What the phone slept: the clock of the coroutines stands still then, the computer's does not. */
    private var slept = 0L

    private fun TestScope.model(): AddDeviceViewModel {
        val vm = AddDeviceViewModel(FakeSessions(FakeWorkspace().also { it.devices = devices }), FakeHostsPort(), elapsed = { testScheduler.currentTime + slept })
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.arrived.collect { arrivals += it } }
        runCurrent()
        return vm
    }

    @Test
    fun aCodeCountsDownForTwoMinutesAndMakesNoSecondOneByItself() = runTest(main.dispatcher) {
        val vm = model()
        vm.open()
        runCurrent()
        assertEquals(AddDeviceStage.Ready("https://studio.example/#pair=one", 120), vm.state.value.stage)
        advanceTimeBy(30_000)
        vm.open()
        runCurrent()
        assertEquals("the same code after a turn of the phone", AddDeviceStage.Ready("https://studio.example/#pair=one", 90), vm.state.value.stage)
        advanceTimeBy(91_000)
        assertEquals(AddDeviceStage.Expired, vm.state.value.stage)
        assertEquals(listOf("pairing"), devices.calls)
        assertEquals(null, vm.link)
    }

    @Test
    fun aTurnOfThePhoneMakesNoCodeForOneThatRanOutAndTheNextVisitDoes() = runTest(main.dispatcher) {
        val vm = model()
        vm.open()
        advanceTimeBy(121_000)
        vm.open(again = true)
        runCurrent()
        assertEquals(AddDeviceStage.Expired, vm.state.value.stage)
        assertEquals(listOf("pairing"), devices.calls)
        vm.open()
        runCurrent()
        assertEquals(listOf("pairing", "pairing"), devices.calls)
    }

    @Test
    fun aPageThatOutlivedTheAppMakesItsCode() = runTest(main.dispatcher) {
        val vm = model()
        vm.open(again = true)
        runCurrent()
        assertEquals(AddDeviceStage.Ready("https://studio.example/#pair=one", 120), vm.state.value.stage)
    }

    @Test
    fun aCodeRunsOutWhileThePhoneSleeps() = runTest(main.dispatcher) {
        val vm = model()
        vm.open()
        runCurrent()
        slept = 300_000
        advanceTimeBy(1_001)
        assertEquals(AddDeviceStage.Expired, vm.state.value.stage)
    }

    @Test
    fun aComputerThatIsTooOldSaysSo() = runTest(main.dispatcher) {
        devices.pairing = PairingResult.TooOld
        val vm = model()
        vm.open()
        runCurrent()
        val stage = vm.state.value.stage as AddDeviceStage.Failed
        assertTrue(stage.message, stage.message.startsWith("Update Troupe on "))
        assertFalse(stage.canRetry)
    }

    @Test
    fun theDeviceThatAsksEndsThePageAndOneThatWaitedBeforeDoesNot() = runTest(main.dispatcher) {
        val vm = model()
        vm.open()
        runCurrent()
        assertEquals(0, arrivals.size)
        devices.show(asking("old"), asking("new"))
        runCurrent()
        assertEquals(listOf(AddDeviceViewModel.Arrival("new", waits = true)), arrivals)
        assertEquals("a used code is gone", AddDeviceStage.Expired, vm.state.value.stage)
    }

    @Test
    fun aDeviceThatGetsInWithoutAskingEndsThePageToo() = runTest(main.dispatcher) {
        val vm = model()
        vm.open()
        runCurrent()
        devices.show(asking("old"), asking("new").copy(name = "Firefox on Linux", ask = null))
        runCurrent()
        assertEquals(listOf(AddDeviceViewModel.Arrival("Firefox on Linux", waits = false)), arrivals)
    }

    @Test
    fun theFirstListAfterTheCodeHoldsNoNewDevice() = runTest(main.dispatcher) {
        devices.state.value = DevicesState.Unknown
        val vm = model()
        vm.open()
        runCurrent()
        devices.show(asking("old"))
        runCurrent()
        assertEquals(0, arrivals.size)
        devices.show(asking("old"), asking("new"))
        runCurrent()
        assertEquals(1, arrivals.size)
    }

    @Test
    fun aComputerNobodyCanReachSaysWhatToTurnOn() = runTest(main.dispatcher) {
        devices.pairing = PairingResult.NoRoute
        val vm = model()
        vm.open()
        runCurrent()
        assertEquals(AddDeviceStage.Failed(DevicesCopy.NO_ROUTE), vm.state.value.stage)
    }

    @Test
    fun aPhoneThatMayNotAddGetsNoButton() = runTest(main.dispatcher) {
        devices.pairing = PairingResult.NotAllowed
        val vm = model()
        vm.open()
        runCurrent()
        assertEquals(AddDeviceStage.Failed(DevicesCopy.LOST_ACCESS, canRetry = false), vm.state.value.stage)
    }
}
