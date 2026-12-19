package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.session.AppearanceMode
import dev.usetroupe.android.core.data.session.InMemoryAppearanceSettings
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.settings.AppSettingsEvent
import dev.usetroupe.android.feature.settings.ThemeChoice
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PreferencesViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val about = AboutThisPhone(deviceName = "Pixel 9", version = "0.1.0-staging")

    @Test
    fun theStateCarriesTheThemeTheAccountThePhoneAndTheBuild() = runTest(main.dispatcher) {
        val vm = PreferencesViewModel(FakeHostsPort(signedIn = true), InMemoryAppearanceSettings(), about) { "" }
        runCurrent()

        val state = vm.state.value
        assertEquals(ThemeChoice.Troupe, state.theme)
        assertTrue(state.signedIn)
        assertEquals("octo", state.connectLogin)
        assertEquals("Pixel 9", state.deviceName)
        assertEquals("0.1.0-staging", state.version)
    }

    @Test
    fun pickingTroupeLightStoresLightAndRedraws() = runTest(main.dispatcher) {
        val appearance = InMemoryAppearanceSettings()
        val vm = PreferencesViewModel(FakeHostsPort(), appearance, about) { "" }

        vm.onEvent(AppSettingsEvent.SetTheme(ThemeChoice.TroupeLight))
        runCurrent()

        assertEquals(AppearanceMode.Light, appearance.mode.value)
        assertEquals(ThemeChoice.TroupeLight, vm.state.value.theme)
    }

    @Test
    fun copyingTheConnectionLogPutsTheRedactedReportOnTheClipboard() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")))
        val sessions = FakeSessions(FakeWorkspace())
        val vm = PreferencesViewModel(hosts, InMemoryAppearanceSettings(), about) {
            ConnectionReport.build(hosts, sessions) { listOf("relay upgrade with Authorization: Bearer tcs_live0123456789") }
        }
        val copied = mutableListOf<String>()
        backgroundScope.launch { vm.clipboard.collect { copied += it } }
        runCurrent()

        vm.onEvent(AppSettingsEvent.CopyConnectionLog)
        runCurrent()

        val report = copied.single()
        assertTrue(report.startsWith("Troupe connection log\nComputer: Studio"))
        assertFalse("secrets are redacted", report.contains("tcs_live0123456789"))
        assertTrue(vm.state.value.logCopied)
    }

    @Test
    fun signingOutForgetsEveryComputerAndAsksForSignIn() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(
            saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"), Fixtures.host(Fixtures.HOST_B, "Laptop", archived = true)),
            signedIn = true,
        )
        val vm = PreferencesViewModel(hosts, InMemoryAppearanceSettings(), about) { "" }
        val nav = mutableListOf<PreferencesNav>()
        backgroundScope.launch { vm.nav.collect { nav += it } }
        runCurrent()

        vm.onEvent(AppSettingsEvent.SignOut)
        runCurrent()

        assertFalse(hosts.account.value.signedIn)
        assertEquals(emptyList<Any>(), hosts.hosts.value)
        assertEquals(listOf(PreferencesNav.SignedOut), nav)
        assertFalse(vm.state.value.signingOut)
    }
}
