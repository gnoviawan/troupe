package dev.usetroupe.android

import android.content.ComponentName
import android.content.IntentFilter
import android.speech.RecognitionService
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.session.InMemoryAppearanceSettings
import dev.usetroupe.android.core.data.session.InMemoryConnectionSettings
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.FakeWorkspaceApi
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.fakes.WorkFixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.feature.hosts.ComputersCopy
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.notifications.NotificationsCopy
import dev.usetroupe.android.nav.AppViewModels
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.nav.computerRows
import dev.usetroupe.android.nav.phoneRows
import dev.usetroupe.android.notifications.Notifications
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.terminal.InMemoryTerminalNotes
import dev.usetroupe.android.terminal.TerminalPort
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.ConnectorsViewModel
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.HomeViewModel
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.NotificationsViewModel
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellMapping
import dev.usetroupe.android.ui.ShellViewModel
import dev.usetroupe.android.ui.TerminalViewModel
import kotlin.math.roundToInt
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.map
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * One capture per top-level route, rendered through the real navigation from ViewModels fed by
 * fakes (no network, no Keystore). 412x915 dp matches the PWA's phone viewport.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class AppRoutesScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    internal class App(
        hosts: FakeHostsPort,
        sessions: FakeSessions,
        place: LastPlace = LastPlace(),
        terminals: TerminalPort = TerminalPort.None,
        drafts: DraftKeeper? = null,
    ) {
        val places = InMemoryLastPlaceStore(place)
        private val hostsVm = HostsViewModel(hosts, sessions, FakeSignIn(), places, clock = { Fixtures.NOW })
        private val launcher = LauncherViewModel(sessions, clock = { Fixtures.NOW }, drafts = drafts, compute = Dispatchers.Main.immediate)
        private val shell = ShellViewModel(sessions, hosts, places, clock = { Fixtures.NOW }, starts = launcher.starts)
        val vms = AppViewModels(
            hosts = hostsVm,
            shell = shell,
            home = HomeViewModel(sessions, shell.state, shell.projectChanges, shell.failures, shell.seen, clock = { Fixtures.NOW }, compute = Dispatchers.Main.immediate),
            chat = ChatViewModel(sessions, places, clock = { Fixtures.NOW }, compute = Dispatchers.Main.immediate, starts = launcher.starts, drafts = drafts, mediaLoader = mediaOf(sessions)),
            launcher = launcher,
            connectors = ConnectorsViewModel(sessions) { _, _, _ -> null },
            settings = SettingsViewModel(
                InMemoryConnectionSettings(),
                hosts,
                sessions,
                InMemoryAppearanceSettings(),
                AboutThisPhone("Pixel 9", "0.1.0-staging", build = "1042"),
                computers = hostsVm.picker.map { picker -> picker.hosts.map(ShellMapping::settingsComputer) },
                rows = computerRows,
                phoneRows = phoneRows(Notifications.None.state),
            ) { "" },
            files = FilesViewModel(sessions, clock = { Fixtures.NOW }),
            github = GithubViewModel(sessions, clock = { Fixtures.NOW }),
            terminal = TerminalViewModel(sessions, terminals, InMemoryTerminalNotes(), shell.state, clock = { Fixtures.NOW }),
            notifications = NotificationsViewModel(Notifications.None, hosts, canAskToUnlock = true),
        )
    }

    private fun savedHosts() = listOf(Fixtures.host(Fixtures.HOST_A, "Studio"), Fixtures.host(Fixtures.HOST_B, "Laptop", relay = false))

    private fun show(app: App, name: String, dark: Boolean = true, before: () -> Unit = {}) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        before()
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/app_$name.png")
    }

    private fun connected(link: LinkState = LinkState.Connected(write = true)): Pair<FakeHostsPort, FakeSessions> {
        val ws = FakeWorkspace().apply { live("c1") }
        return FakeHostsPort(saved = savedHosts(), signedIn = true) to FakeSessions(ws, link)
    }

    /** A rotation or a dark-mode switch: the saved stack and the project name being edited come back. */
    @Test
    fun settingsSurvivesRecreation() {
        val (hosts, sessions) = connected()
        val app = App(hosts, sessions, LastPlace(hostId = Fixtures.HOST_A, chatId = "c1"))
        val restoration = StateRestorationTester(composeRule)
        restoration.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        app.vms.shell.onEvent(ShellEvent.OpenSettings)
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Projects").performScrollTo().performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("/src/troupe-web").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Name").performClick()
        composeRule.waitForIdle()

        restoration.emulateSavedInstanceStateRestore()
        composeRule.waitForIdle()

        composeRule.onNodeWithText("Rename project").assertExists()
        composeRule.onNodeWithText(SettingsCopy.SAVE).assertExists()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/app_08_settings_restored_dark.png")
    }

    /** Android brings the app back on a project's page before the computer has sent its projects. */
    @Test
    fun aProjectsPageHasItsFrameBeforeTheProjectsAreThere() {
        val ws = FakeWorkspace()
        val app = App(FakeHostsPort(saved = savedHosts(), signedIn = true), FakeSessions(ws))
        show(app, "08b_project_not_there_yet_dark") {
            app.vms.shell.onEvent(ShellEvent.OpenSettings)
            composeRule.waitForIdle()
            composeRule.onNodeWithText("Projects").performScrollTo().performClick()
            composeRule.waitForIdle()
            composeRule.onNodeWithText("/src/troupe-web").performClick()
            composeRule.waitForIdle()
            ws.projects.value = ProjectsState()
        }
        composeRule.onNodeWithText("Folder").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Back").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Projects").assertExists()
    }

    @Test
    fun settingsSaysWhatThisPhoneNotifiesAboutAndOpensThePage() {
        val (hosts, sessions) = connected()
        val app = App(hosts, sessions)
        show(app, "08c_settings_dark") { app.vms.shell.onEvent(ShellEvent.OpenSettings) }
        composeRule.onNode(hasText("Notifications") and hasText(NotificationsCopy.OFF)).performScrollTo().performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText(NotificationsCopy.LEAD).assertExists()
        composeRule.onNodeWithContentDescription("Back").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Appearance").assertExists()
    }

    @Test
    fun signIn() = show(App(FakeHostsPort(), FakeSessions()), "01_sign_in_dark")

    @Test
    fun signInLight() = show(App(FakeHostsPort(), FakeSessions()), "01_sign_in_light", dark = false)

    @Test
    fun noHosts() = show(App(FakeHostsPort(signedIn = true), FakeSessions()), "02_no_computers_dark")

    @Test
    fun pairCode() {
        val app = App(FakeHostsPort(), FakeSessions())
        show(app, "03_pair_code_dark") { composeRule.onNodeWithText("Pair with a code instead").performClick() }
    }

    @Test
    fun home() {
        val (hosts, sessions) = connected()
        show(App(hosts, sessions), "04_home_dark")
    }

    @Test
    fun homeLight() {
        val (hosts, sessions) = connected()
        show(App(hosts, sessions), "04_home_light", dark = false)
    }

    @Test
    fun homeFirstDay() {
        val ws = FakeWorkspace(chats = emptyList())
        show(App(FakeHostsPort(saved = savedHosts(), signedIn = true), FakeSessions(ws)), "04b_home_first_day_dark")
    }

    @Test
    fun scopeSheet() {
        val (hosts, sessions) = connected()
        val app = App(hosts, sessions)
        show(app, "05_scope_sheet_dark") { app.vms.shell.onEvent(ShellEvent.OpenScope()) }
    }

    @Test
    fun scopeSheetRetrying() {
        val (hosts, sessions) = connected(LinkState.Reconnecting(3, detail = "Relay refused (503 computer offline)"))
        val app = App(hosts, sessions)
        show(app, "06_scope_sheet_retrying_dark") { app.vms.shell.onEvent(ShellEvent.OpenScope()) }
    }

    @Test
    fun manageComputers() {
        val (hosts, sessions) = connected()
        val app = App(hosts, sessions)
        show(app, "06c_computers_page_dark") {
            app.vms.shell.onEvent(ShellEvent.OpenScope())
            app.vms.shell.onEvent(ShellEvent.OpenManageComputers)
        }
        composeRule.onNodeWithContentDescription(ComputersCopy.ADD).assertExists()
    }

    @Test
    fun search() {
        val (hosts, sessions) = connected()
        val app = App(hosts, sessions)
        show(app, "17_search_dark") {
            app.vms.shell.onEvent(ShellEvent.OpenSearch)
            composeRule.waitForIdle()
            composeRule.onNodeWithContentDescription("Search").performTextInput("e")
        }
    }

    @Test
    fun terminalTab() {
        val (hosts, sessions) = connected()
        show(App(hosts, sessions), "18_terminal_tab_dark") {
            composeRule.onNode(hasContentDescription("Terminal") and hasClickAction()).performClick()
        }
    }

    @Test
    fun chat() {
        val (hosts, sessions) = connected()
        show(App(hosts, sessions, LastPlace(hostId = Fixtures.HOST_A, chatId = "c1")), "07_chat_restored_dark")
    }

    @Test
    fun chatLight() {
        val (hosts, sessions) = connected()
        show(App(hosts, sessions, LastPlace(hostId = Fixtures.HOST_A, chatId = "c1")), "07_chat_restored_light", dark = false)
    }

    /** Opens Work from the line over the input, on [tab]. */
    private fun openWork(tab: String) {
        composeRule.onNodeWithTag("work-line").performClick()
        composeRule.waitForIdle()
        composeRule.onNode(hasText(tab, substring = true) and SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)).performClick()
    }

    /** A restored chat whose finished turn did real work: a thought, reads, a subagent, two edits, a test run, a plan. */
    private fun workChat(): App {
        // No repository: Changes counts the files this chat's calls changed.
        val ws = FakeWorkspace(files = FakeWorkspaceApi(isRepo = false)).apply {
            live(WorkFixtures.CHAT)
            transcript(WorkFixtures.CHAT, WorkFixtures.transcript())
        }
        val hosts = FakeHostsPort(saved = savedHosts(), signedIn = true)
        return App(hosts, FakeSessions(ws), LastPlace(hostId = Fixtures.HOST_A, chatId = WorkFixtures.CHAT))
    }

    @Test
    fun chatWork() = show(workChat(), "13_chat_work_dark")

    @Test
    fun chatWorkLight() = show(workChat(), "13_chat_work_light", dark = false)

    @Test
    fun chatWorkExpanded() = show(workChat(), "14_chat_work_expanded_dark") {
        composeRule.onNodeWithText("Worked", substring = true).performClick()
    }

    @Test
    fun chatWorkChangesSheet() = show(workChat(), "15_chat_work_changes_sheet_dark") {
        openWork("Changes")
    }

    @Test
    fun chatWorkSubagentsSheet() = show(workChat(), "16_chat_work_subagents_sheet_dark") {
        openWork("Subagents")
    }

    /** A subagent opened from the Work sheet: the same chat screen, "From Claude Code". */
    @Test
    fun chatWorkSubagent() {
        val app = workChat()
        show(app, "19_chat_work_subagent_dark") {
            openWork("Subagents")
            composeRule.waitForIdle()
            app.vms.chat.onWork(WorkEvent.OpenSubagent(WorkFixtures.DISPATCH, listOf(WorkFixtures.DISPATCH)))
        }
    }

    /** Back goes to the chat, the Work sheet still up on Subagents. */
    @Test
    fun chatWorkSubagentBack() {
        val app = workChat()
        show(app, "20_chat_work_subagent_back_dark") {
            openWork("Subagents")
            composeRule.waitForIdle()
            app.vms.chat.onWork(WorkEvent.OpenSubagent(WorkFixtures.DISPATCH, listOf(WorkFixtures.DISPATCH)))
            composeRule.waitForIdle()
            composeRule.onNodeWithContentDescription("Back").performClick()
        }
    }

    @Test
    fun chatViewOnly() {
        val (hosts, sessions) = connected(LinkState.Connected(write = false))
        show(App(hosts, sessions, LastPlace(hostId = Fixtures.HOST_A, chatId = "c1")), "08_chat_view_only_dark")
    }

    @Test
    fun aStarterOpensHomesComposerOverAChat() {
        val (hosts, sessions) = connected()
        val app = App(hosts, sessions, LastPlace(hostId = Fixtures.HOST_A, chatId = "c1"))
        show(app, "09_starter_quick_chat_dark") {
            app.vms.shell.onEvent(ShellEvent.SetFilter(ChatFilter.Quick))
            composeRule.waitForIdle()
            app.vms.shell.onEvent(ShellEvent.StartFromStarter("Explain this error"))
        }
        composeRule.onNodeWithText("Explain this error").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Quick chat, no project, change").assertIsDisplayed()
    }

    /**
     * Home and a chat draw one composer: the same tagged controls at the same places in the card. A screen that goes back to a toolbar of its own fails here.
     */
    @Test
    fun oneComposerOnHomeAndInAChat() {
        phoneWithSpeech()
        val (hosts, sessions) = connected()
        val ws = sessions.workspace.value as FakeWorkspace
        ws.live("c2")
        ws.files.skillList = listOf(AgentSkill("release-notes", "Write the release notes", "project", "/src/troupe-web/.agents/skills/release-notes/SKILL.md"))
        listOf("c1", "c2").forEach { ws.liveControls[it] = MutableStateFlow(Fixtures.controls.copy(modes = null)) }
        val app = App(hosts, sessions)
        show(app, "02_home_composer_dark")
        fun type(text: String) = app.vms.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft(text)))

        val home = composerStates("home", ::type)
        app.vms.shell.onEvent(ShellEvent.SelectChat("c2"))
        composeRule.waitForIdle()
        val chat = composerStates("chat") { app.vms.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft(it))) }

        assertEquals("Home's card is the chat's card", chat, home)
    }

    /** Captures idle, typing, the `/` menu and a picked skill, and returns each control's left, top, right and bottom, from the input down. */
    private fun composerStates(screen: String, type: (String) -> Unit): Map<String, List<Int>> {
        composeRule.onNode(hasSetTextAction()).performClick()
        composeRule.waitForIdle()
        listOf("idle" to "", "typing" to "Fix the flaky login test", "slash" to "/").forEach { (name, text) ->
            type(text)
            composeRule.waitForIdle()
            if (name == "slash") composeRule.onNodeWithTag("slash-menu").assertIsDisplayed()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/one_composer/$name-$screen.png")
        }
        type("Write it with /release")
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("/release-notes, ", substring = true).performClick()
        composeRule.waitForIdle()
        val shown = composeRule.onNode(hasSetTextAction() and hasAnyAncestor(hasTestTag("composer-input")), useUnmergedTree = true)
            .fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        assertEquals("$screen draws the pill, with a no-break space for its glyph", "Write it with \u00A0release-notes ", shown)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/one_composer/picked-$screen.png")
        type("")
        composeRule.waitForIdle()
        val tags = listOf("composer-input", "composer-add", "agent-picker", "composer-mic", "composer-send")
        val top = inputTop()
        return tags.associateWith { tag ->
            val at = composeRule.onNodeWithTag(tag, useUnmergedTree = true).assertIsDisplayed().getUnclippedBoundsInRoot()
            listOf(at.left, at.top - top, at.right, at.bottom - top).map { it.value.roundToInt() }
        }
    }

    /** The field's tag is on a box the card merges, so only the unmerged tree has it. */
    private fun inputTop(): Dp = composeRule.onNodeWithTag("composer-input", useUnmergedTree = true).getUnclippedBoundsInRoot().top

    /** The mic shows only on a phone with a speech recognizer; Robolectric has none. */
    private fun phoneWithSpeech() {
        val recognizer = ComponentName("dev.usetroupe.test", "Recognizer")
        shadowOf(RuntimeEnvironment.getApplication().packageManager).apply {
            addServiceIfNotPresent(recognizer)
            addIntentFilterForService(recognizer, IntentFilter(RecognitionService.SERVICE_INTERFACE))
        }
    }

    /** A new chat's first screen while its agent starts: the message, "Starting …", and Send turned spinner. */
    private fun newChatStarting(theme: String) {
        val (hosts, sessions) = connected()
        (sessions.workspace.value as FakeWorkspace).agentStart = { awaitCancellation() }
        val app = App(hosts, sessions)
        show(app, "21_new_chat_starting_$theme", dark = theme == "dark") {
            app.vms.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Write the release notes for 0.8")))
            composeRule.waitForIdle()
            composeRule.onNodeWithContentDescription("Start chat").performClick()
        }
        composeRule.onNodeWithText("Starting Claude Code…").assertIsDisplayed()
    }

    @Test
    fun newChatStartingDark() = newChatStarting("dark")

    @Test
    fun newChatStartingLight() = newChatStarting("light")

    /** The new chat's page is the same page once the host has the chat, whatever is typed on it. */
    @Test
    fun aStartedChatKeepsItsPage() {
        val (hosts, sessions) = connected()
        val ws = sessions.workspace.value as FakeWorkspace
        val up = CompletableDeferred<Unit>()
        ws.agentStart = up::await
        ws.transcript("c-new", TranscriptModel(SessionId("c-new")))
        val app = App(hosts, sessions)
        show(app, "22_new_chat_started_dark") {
            app.vms.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Write the release notes for 0.8")))
            composeRule.waitForIdle()
            composeRule.onNodeWithContentDescription("Start chat").performClick()
            composeRule.waitForIdle()
            app.vms.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft("And tag it")))
            up.complete(Unit)
            composeRule.waitForIdle()
            ws.echo("c-new", "Write the release notes for 0.8")
        }
        composeRule.onNodeWithText("Claude Code is thinking").assertIsDisplayed()
        composeRule.onNodeWithText("And tag it").assertIsDisplayed()
        composeRule.onNodeWithText("Load more", substring = true).assertDoesNotExist()
    }

    /** An agent that does not start: back on the composer with the message and the reason. */
    private fun newChatFailed(theme: String) {
        val (hosts, sessions) = connected()
        val ws = sessions.workspace.value as FakeWorkspace
        val up = CompletableDeferred<Unit>()
        ws.agentStart = up::await
        ws.newChatResult = NewChatResult.Failed("spawn_failed", "npx not found")
        val app = App(hosts, sessions)
        show(app, "23_new_chat_failed_$theme", dark = theme == "dark") {
            app.vms.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("Write the release notes for 0.8")))
            composeRule.waitForIdle()
            composeRule.onNodeWithContentDescription("Start chat").performClick()
            composeRule.waitForIdle()
            up.complete(Unit)
        }
        composeRule.onNodeWithText("npx not found").assertIsDisplayed()
        composeRule.onNodeWithText("Write the release notes for 0.8").assertIsDisplayed()
    }

    @Test
    fun newChatFailedDark() = newChatFailed("dark")

    @Test
    fun newChatFailedLight() = newChatFailed("light")

    @Test
    fun pendingApproval() {
        val (hosts, sessions) = connected(LinkState.Pending("K7Q2"))
        show(App(hosts, sessions), "10_cover_pending_dark")
    }

    @Test
    fun needsPairing() {
        val (hosts, sessions) = connected(LinkState.NeedsPairing(rejected = false))
        show(App(hosts, sessions), "11_cover_needs_pairing_dark")
    }

    @Test
    fun policyOff() {
        val (hosts, sessions) = connected(LinkState.PolicyOff)
        show(App(hosts, sessions), "12_cover_policy_off_dark")
    }
}
