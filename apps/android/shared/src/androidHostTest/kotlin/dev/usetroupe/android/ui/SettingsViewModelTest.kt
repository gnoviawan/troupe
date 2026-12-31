package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.session.AppearanceMode
import dev.usetroupe.android.core.data.session.InMemoryAppearanceSettings
import dev.usetroupe.android.core.data.session.InMemoryConnectionSettings
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.fakes.FakeDevices
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.hosts.ChangesRefusal
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.settings.BugReportStage
import dev.usetroupe.android.feature.settings.BugReportUi
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.feature.settings.SettingsLink
import dev.usetroupe.android.feature.settings.WatchOnly
import dev.usetroupe.android.feature.settings.ThemeChoice
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SettingsViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val about = AboutThisPhone(deviceName = "Pixel 9", version = "0.1.0-staging", build = "1042", os = "Android 15")

    private fun vm(
        hosts: FakeHostsPort = FakeHostsPort(),
        appearance: InMemoryAppearanceSettings = InMemoryAppearanceSettings(),
        settings: InMemoryConnectionSettings = InMemoryConnectionSettings(),
        workspace: HostWorkspace? = null,
        sessions: SessionPort = FakeSessions(workspace),
        computers: List<SettingsComputer> = emptyList(),
        report: () -> String = { "" },
    ) = SettingsViewModel(settings, hosts, sessions, appearance, about, flowOf(computers), connectionReport = report)

    private val studio = SettingsComputer(Fixtures.HOST_A, "Studio", ComputerStatus.Online, inUse = true)
    private val laptop = SettingsComputer(Fixtures.HOST_B, "Laptop", ComputerStatus.Online)

    @Test
    fun theStateCarriesTheAccountTheComputerInUseAndTheBuild() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true)
        val vm = vm(hosts = hosts, workspace = FakeWorkspace(), computers = listOf(laptop, studio))
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()

        val state = vm.state.value
        assertEquals(ThemeChoice.Dark, state.theme)
        assertTrue(state.signedIn)
        assertEquals("octo", state.connectLogin)
        assertEquals(studio, state.computer)
        assertTrue(state.canSignOut)
        assertEquals("0.1.0-staging", state.version)
        assertEquals("1042", state.build)
    }

    @Test
    fun cardsInRepliesAreTheComputersSetting() = runTest(main.dispatcher) {
        val computer = FakeWorkspace()
        val vm = vm(workspace = computer)
        runCurrent()
        assertEquals(false, vm.state.value.cards)

        vm.onEvent(SettingsEvent.SetCards(true))
        runCurrent()
        assertTrue(computer.cards.value)
        assertEquals(true, vm.state.value.cards)
        assertFalse(vm.state.value.cardsNotSaved)

        computer.refusesCards = true
        vm.onEvent(SettingsEvent.SetCards(false))
        runCurrent()
        assertEquals(true, vm.state.value.cards)
        assertTrue(vm.state.value.cardsNotSaved)

        vm.onOpened()
        runCurrent()
        assertFalse("another visit", vm.state.value.cardsNotSaved)
    }

    @Test
    fun aCardsSettingThatWasSavedTakesTheRefusalOfTheTapBeforeAway() = runTest(main.dispatcher) {
        val answers = Channel<Boolean>()
        val fake = FakeWorkspace()
        val vm = vm(workspace = object : HostWorkspace by fake { override suspend fun setCards(on: Boolean) = answers.receive() })
        runCurrent()
        vm.onEvent(SettingsEvent.SetCards(true))
        vm.onEvent(SettingsEvent.SetCards(true))
        runCurrent()
        answers.send(false)
        runCurrent()
        assertTrue(vm.state.value.cardsNotSaved)
        answers.send(true)
        runCurrent()
        assertFalse(vm.state.value.cardsNotSaved)
    }

    @Test
    fun aReportThatWasNotSentIsStillThereTheNextTimeAndASentOneIsNot() = runTest(main.dispatcher) {
        val vm = vm(workspace = FakeWorkspace())
        runCurrent()
        fun report() = vm.state.value.bugReport

        vm.onEvent(SettingsEvent.OpenBugReport)
        vm.onEvent(SettingsEvent.BugDescriptionChange("After a long turn"))
        vm.onEvent(SettingsEvent.SubmitBugReport)
        vm.onEvent(SettingsEvent.CloseBugReport)
        runCurrent()
        assertNull(report())
        vm.onEvent(SettingsEvent.OpenBugReport)
        runCurrent()
        assertEquals(BugReportUi(title = "", description = "After a long turn"), report())

        vm.onEvent(SettingsEvent.BugTitleChange("Chat froze"))
        vm.onEvent(SettingsEvent.CloseBugReport)
        vm.onEvent(SettingsEvent.OpenBugReport)
        runCurrent()
        assertEquals(BugReportUi(title = "Chat froze", description = "After a long turn"), report())

        vm.onEvent(SettingsEvent.SubmitBugReport)
        runCurrent()
        assertEquals(BugReportStage.CopiedInstead(null), report()?.stage)
        vm.onEvent(SettingsEvent.CloseBugReport)
        vm.onEvent(SettingsEvent.OpenBugReport)
        runCurrent()
        assertEquals(BugReportUi(), report())
    }

    @Test
    fun theCardsSwitchWaitsForWhatTheComputerHasStored() = runTest(main.dispatcher) {
        val computer = FakeWorkspace().apply { cardsKnown.value = false }
        val vm = vm(workspace = computer)
        runCurrent()
        assertNull(vm.state.value.cards)

        computer.cardsKnown.value = true
        runCurrent()
        assertEquals(false, vm.state.value.cards)
    }

    @Test
    fun whetherThisPhoneMayApproveComesFromTheListOfDevices() = runTest(main.dispatcher) {
        fun device(id: String, may: Boolean?) = ComputerDevice(DeviceId(id), id, "", 1, DeviceAccess.FullControl, mayApprove = may)
        val devices = FakeDevices(device("phone", false), device("laptop", true))
        val vm = vm(sessions = FakeSessions(FakeWorkspace().also { it.devices = devices }, LinkState.Connected(write = true, deviceId = "phone")), computers = listOf(studio))
        runCurrent()
        assertEquals(false, vm.state.value.computer?.mayApprove)
        devices.show(device("phone", true), device("laptop", false))
        runCurrent()
        assertEquals(true, vm.state.value.computer?.mayApprove)
        devices.show(device("phone", null))
        runCurrent()
        assertEquals("an older computer does not say it", true, vm.state.value.computer?.mayApprove)
    }

    @Test
    fun aViewOnlyLinkSaysWhyAndFollowsTheRequestForAccess() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace(), LinkState.Connected(write = false))
        val vm = vm(sessions = sessions, computers = listOf(studio))
        runCurrent()
        fun watch() = vm.state.value.computer?.watch
        assertEquals(WatchOnly("This phone can only watch. You can change that in Settings on Studio."), watch())

        sessions.setDeviceChanges(DeviceChangesBannerUi(ChangesRequestStatus.Available))
        runCurrent()
        assertEquals(WatchOnly("This phone can only watch.", ask = "Ask for access"), watch())
        vm.onEvent(SettingsEvent.AskForAccess)
        assertEquals(listOf(Fixtures.HOST_A), sessions.asks)

        sessions.setDeviceChanges(DeviceChangesBannerUi(ChangesRequestStatus.Requested, code = "418207"))
        runCurrent()
        assertEquals("418 207", watch()?.code)
        assertNull(watch()?.ask)

        sessions.setDeviceChanges(DeviceChangesBannerUi(ChangesRequestStatus.Refused, refusal = ChangesRefusal.HostViewOnly))
        runCurrent()
        assertNull("the computer lets no phone change it", watch()?.ask)

        sessions.setLink(LinkState.Reconnecting(attempt = 1, write = false))
        runCurrent()
        assertEquals("a drop leaves the card where it is", true, watch() != null)

        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertNull(watch())
    }

    @Test
    fun withNoComputerThereIsNoCardsSwitch() = runTest(main.dispatcher) {
        val vm = vm()
        runCurrent()
        assertNull(vm.state.value.cards)
    }

    @Test
    fun theThemeIsStoredForEachOfItsThreeChoices() = runTest(main.dispatcher) {
        val appearance = InMemoryAppearanceSettings()
        val vm = vm(appearance = appearance)

        for ((choice, mode) in listOf(
            ThemeChoice.Light to AppearanceMode.Light,
            ThemeChoice.System to AppearanceMode.System,
            ThemeChoice.Dark to AppearanceMode.Dark,
        )) {
            vm.onEvent(SettingsEvent.SetTheme(choice))
            runCurrent()
            assertEquals(mode, appearance.mode.value)
            assertEquals(choice, vm.state.value.theme)
        }
    }

    @Test
    fun theDictationLanguageFollowsItsSettingAndTheSheetOpensAndCloses() = runTest(main.dispatcher) {
        val language = MutableStateFlow("English")
        val vm = SettingsViewModel(
            InMemoryConnectionSettings(), FakeHostsPort(), FakeSessions(), InMemoryAppearanceSettings(), about,
            connectionReport = { "" }, dictationLanguage = language,
        )
        runCurrent()
        assertEquals("English", vm.state.value.dictationLanguage)
        language.value = "Indonesian"
        vm.onEvent(SettingsEvent.OpenDictationLanguage)
        runCurrent()
        assertEquals("Indonesian", vm.state.value.dictationLanguage)
        assertTrue(vm.state.value.choosingDictationLanguage)
        vm.onEvent(SettingsEvent.CloseDictationLanguage)
        runCurrent()
        assertFalse(vm.state.value.choosingDictationLanguage)
    }

    @Test
    fun systemFollowsThePhoneAndTheStoredWordsReadBack() {
        assertTrue(AppearanceMode.System.isDark(systemDark = true))
        assertFalse(AppearanceMode.System.isDark(systemDark = false))
        assertTrue(AppearanceMode.Dark.isDark(systemDark = false))
        assertFalse(AppearanceMode.Light.isDark(systemDark = true))
        assertEquals(AppearanceMode.System, AppearanceMode.of("system"))
        assertEquals(AppearanceMode.Dark, AppearanceMode.of(null))
    }

    @Test
    fun thePlainLanSwitchIsStoredAndShown() = runTest(main.dispatcher) {
        val settings = InMemoryConnectionSettings()
        val vm = vm(settings = settings)
        runCurrent()
        assertFalse(vm.state.value.allowCleartextDirect)

        vm.onEvent(SettingsEvent.AllowCleartextDirect(true))
        runCurrent()

        assertTrue(settings.allowCleartextDirect.value)
        assertTrue(vm.state.value.allowCleartextDirect)
    }

    @Test
    fun copyingTheConnectionLogPutsTheRedactedReportOnTheClipboard() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")))
        val sessions = FakeSessions(FakeWorkspace())
        val vm = vm(hosts = hosts) {
            ConnectionReport.build(hosts, sessions) { listOf("relay upgrade with Authorization: Bearer tcs_live0123456789") }
        }
        val copied = mutableListOf<String>()
        backgroundScope.launch { vm.clipboard.collect { copied += it } }
        runCurrent()

        vm.onEvent(SettingsEvent.CopyConnectionLog)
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
        val vm = vm(hosts = hosts)
        val nav = mutableListOf<SettingsNav>()
        backgroundScope.launch { vm.nav.collect { nav += it } }
        runCurrent()

        vm.onEvent(SettingsEvent.SignOut)
        runCurrent()

        assertFalse(hosts.account.value.signedIn)
        assertEquals(emptyList<Any>(), hosts.hosts.value)
        assertEquals(listOf<SettingsNav>(SettingsNav.SignedOut), nav)
        assertFalse(vm.state.value.signingOut)
    }

    @Test
    fun everyRowGoesToItsPage() = runTest(main.dispatcher) {
        val vm = vm()
        val nav = mutableListOf<SettingsNav>()
        backgroundScope.launch { vm.nav.collect { nav += it } }
        runCurrent()

        vm.onEvent(SettingsEvent.OpenComputers)
        vm.onEvent(SettingsEvent.OpenAccount)
        vm.onEvent(SettingsEvent.OpenAbout)
        vm.onEvent(SettingsEvent.Open(SettingsLink.Skills))
        runCurrent()

        assertEquals(listOf(SettingsNav.Computers, SettingsNav.Account, SettingsNav.About, SettingsNav.Open(SettingsLink.Skills)), nav)
    }

    @Test
    fun aReportTheComputerFilesShowsItsIssue() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply {
            bugReplies += """{"success":true,"data":{"appVersion":"0.7.0","os":"linux","arch":"x64","channel":"stable","runId":"r","collectedAt":"t","logAvailable":false,"logTruncated":false,"logTail":""}}"""
            bugReplies += """{"success":true,"data":{"kind":"submitted","issueUrl":"https://github.com/o/r/issues/7"}}"""
        }
        val vm = vm(workspace = ws)
        val nav = mutableListOf<SettingsNav>()
        backgroundScope.launch { vm.nav.collect { nav += it } }
        runCurrent()

        vm.onEvent(SettingsEvent.OpenBugReport)
        vm.onEvent(SettingsEvent.SubmitBugReport)
        assertEquals(SettingsCopy.BUG_TITLE_EMPTY, vm.state.value.bugReport?.error)

        vm.onEvent(SettingsEvent.BugTitleChange("Chat froze"))
        vm.onEvent(SettingsEvent.SubmitBugReport)
        runCurrent()

        assertEquals(listOf("/log/diagnostics", "/log/report-bug"), ws.bugRoutes)
        assertEquals(BugReportStage.Filed("https://github.com/o/r/issues/7"), vm.state.value.bugReport?.stage)
        vm.onEvent(SettingsEvent.OpenFiledIssue)
        runCurrent()
        assertEquals(listOf<SettingsNav>(SettingsNav.OpenUrl("https://github.com/o/r/issues/7")), nav)
    }

    @Test
    fun aReportTheComputerCannotFileIsCopiedAndTheIssuePageOpens() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val vm = vm(workspace = ws) { "Troupe connection log\nState: connected" }
        val nav = mutableListOf<SettingsNav>()
        val copied = mutableListOf<String>()
        backgroundScope.launch { vm.nav.collect { nav += it } }
        backgroundScope.launch { vm.clipboard.collect { copied += it } }
        runCurrent()

        vm.onEvent(SettingsEvent.OpenBugReport)
        vm.onEvent(SettingsEvent.BugTitleChange("Chat froze"))
        vm.onEvent(SettingsEvent.BugDescriptionChange("After a long turn"))
        vm.onEvent(SettingsEvent.SubmitBugReport)
        runCurrent()

        assertEquals(BugReportStage.CopiedInstead(null), vm.state.value.bugReport?.stage)
        val body = copied.single()
        assertTrue(body.startsWith("## Chat froze\n\nAfter a long turn"))
        assertTrue("- **Troupe for Android:** 0.1.0-staging (1042) (Android 15)" in body)
        assertTrue("State: connected" in body)
        val url = (nav.single() as SettingsNav.OpenUrl).url
        assertTrue(url.startsWith("https://github.com/gnoviawan/troupe/issues/new?title=Chat%20froze&body="))

        vm.onEvent(SettingsEvent.CloseBugReport)
        assertNull(vm.state.value.bugReport)
    }
}
