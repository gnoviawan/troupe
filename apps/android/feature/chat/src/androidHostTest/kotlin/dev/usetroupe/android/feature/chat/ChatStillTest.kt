package dev.usetroupe.android.feature.chat

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.shiftsBetween
import dev.usetroupe.android.feature.chat.composer.AccountUse
import dev.usetroupe.android.core.design.shiftsWhen
import dev.usetroupe.android.feature.chat.composer.AddPage
import dev.usetroupe.android.feature.chat.composer.AddToChatSheet
import dev.usetroupe.android.feature.chat.composer.AssistFailure
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.composer.ComposerScreen
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.feature.chat.composer.HomePage
import dev.usetroupe.android.feature.chat.composer.LauncherConnector
import dev.usetroupe.android.feature.chat.composer.LauncherProject
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.feature.chat.composer.LauncherUiState
import dev.usetroupe.android.feature.chat.composer.LauncherWorkspace
import dev.usetroupe.android.feature.chat.composer.LauncherWorktree
import dev.usetroupe.android.feature.chat.composer.MenuFakes
import dev.usetroupe.android.feature.chat.composer.PickerFakes
import dev.usetroupe.android.feature.chat.composer.RecentPhoto
import dev.usetroupe.android.feature.chat.composer.RecentPhotoSource
import dev.usetroupe.android.feature.chat.composer.RecentPhotos
import dev.usetroupe.android.feature.chat.connectors.ChatConnectorsUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorFakes
import dev.usetroupe.android.feature.chat.connectors.ConnectorListUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorStatusUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorsUiState
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.WorkFakes
import dev.usetroupe.android.feature.chat.work.WorkTab
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What the computer or the phone says late into the composer and its sheets moves nothing in them. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ChatStillTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val none = emptyList<String>()
    private val photos = RecentPhotos.Shown((1..5).map { RecentPhoto("photo-$it", ImageBitmap(76, 76)) })

    private data class Add(val assist: ComposerAssist, val photos: RecentPhotos, val attached: Set<String> = emptySet())

    private fun add(from: Add, to: Add, except: (String) -> Boolean = { false }) = composeRule.shiftsBetween(from, to, except = except, stays = "Close") {
        Box(Modifier.fillMaxSize()) {
            AddToChatSheet(
                visible = true,
                enabled = true,
                assist = it.assist,
                attached = it.attached,
                onDismiss = {},
                onPick = {},
                onAssist = {},
                recent = RecentPhotoSource(it.photos, allow = {}, toggle = { _, _ -> }),
            )
        }
    }

    private fun page(from: ComposerAssist, to: ComposerAssist, except: (String) -> Boolean = { false }) = add(Add(from, photos), Add(to, photos), except)

    private val whole = Add(ConnectorFakes.add, photos)

    @Test
    fun aPickedPhotoMovesNoOther() = assertEquals(none, add(whole, whole.copy(attached = setOf("photo-1"))))

    @Test
    fun theSkillsArriveInTheAddSheet() = assertEquals(none, add(whole.copy(assist = whole.assist.copy(skills = emptyList(), commands = emptyList())), whole))

    /** The chats that match come up at once; the files wait for the computer. */
    @Test
    fun aSearchForAFileKeepsItsFieldAndSaysThatItRuns() {
        val typed = MenuFakes.page(AddPage.Mention, "login").copy(files = FileSearch.Loading("login"))
        assertEquals(none, page(MenuFakes.page(AddPage.Mention), typed, except = { it.startsWith("mention-chat") || it in listOf("Chats", "Fix the flaky login test", "troupe-web") }))
        composeRule.onNodeWithContentDescription("Searching").assertIsDisplayed()
        composeRule.onNodeWithText("Fix the flaky login test").assertIsDisplayed()
        listOf("Rate limit the upload route", "settings.tsx").forEach { composeRule.onNodeWithText(it).assertDoesNotExist() }
    }

    @Test
    fun aChangedFileStaysWhileItsNameIsTyped() {
        val typed = MenuFakes.page(AddPage.Mention, "sett").copy(files = FileSearch.Loading("sett"))
        assertEquals(none, page(MenuFakes.page(AddPage.Mention), typed, except = { it !in listOf("Changed", "settings.tsx", "Close") }))
        composeRule.onNodeWithText("theme.css").assertDoesNotExist()
    }

    @Test
    fun theFilesFoundStayWhileTheNextLetterIsSearched() {
        val found = MenuFakes.addMentionFound
        assertEquals(none, page(found, found.copy(files = FileSearch.Loading("logi"), local = found.local.copy(sheetQuery = "logi"))))
        composeRule.onNodeWithText("login-form.tsx").assertIsDisplayed()
        composeRule.onNodeWithText("Fix the flaky login test").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Searching").assertIsDisplayed()
    }

    @Test
    fun aSearchThatIsTriedAgainSaysSoAndMovesNothing() {
        val failed = MenuFakes.page(AddPage.Mention, "login").copy(files = FileSearch.Failed("login", AssistFailure.Failed))
        assertEquals(none, page(failed, failed.copy(files = FileSearch.Loading("login"))))
        composeRule.onNodeWithContentDescription("Searching").assertIsDisplayed()
        composeRule.onNodeWithText("Try again").assertIsNotEnabled()
    }

    @Test
    fun aSearchThatFindsNothingKeepsItsField() = assertEquals(
        none,
        page(MenuFakes.page(AddPage.Mention), MenuFakes.page(AddPage.Mention, "zzq").copy(files = FileSearch.Done("zzq", emptyList()))),
    )

    @Test
    fun theListOfConnectorsArrivesOnItsPage() = assertEquals(none, page(ConnectorFakes.page(ConnectorsUiState(ConnectorListUi.Loading)), ConnectorFakes.page(ConnectorFakes.state())))

    @Test
    fun whatAConnectorDoesArrivesInItsRow() = assertEquals(
        none,
        page(
            ConnectorFakes.page(ConnectorFakes.state(ConnectorFakes.known.map { row -> row.copy(status = row.status.takeIf { row.on }?.let { ConnectorStatusUi.Checking }) })),
            ConnectorFakes.page(ConnectorFakes.state(ConnectorFakes.known)),
        ),
    )

    @Test
    fun aSwitchedConnectorMovesNoOther() = assertEquals(
        none,
        page(ConnectorFakes.page(ConnectorFakes.state(chat = ChatConnectorsUi.Current)), ConnectorFakes.page(ConnectorFakes.state(chat = ChatConnectorsUi.Previous()))),
    )

    private val start = PickerFakes.newChat.copy(
        computerName = "Studio",
        // "notes" is a folder without Git.
        projects = listOf(
            LauncherProject("p1", "troupe-web", branch = "main", hasFolder = true),
            LauncherProject("p2", "billing-api", branch = "feat/invoices", hasFolder = true),
            LauncherProject("p3", "notes", hasFolder = true),
        ),
        workspace = LauncherWorkspace(
            branch = "main",
            bases = listOf("main", "dev", "feat/login"),
            proposedBranch = "chat/1a2b3c4d",
            worktrees = listOf(LauncherWorktree("/w/login", "login-fix", "fix/login"), LauncherWorktree("/w/docs", "docs", "docs/setup")),
        ),
    )

    private fun home(from: LauncherUiState, to: LauncherUiState, textScale: Float = 1f) =
        composeRule.shiftsBetween(from, to, textScale, stays = "Close".takeIf { to.sheet != null }) { HomePage(it) }

    @Test
    fun theBranchesOfTheProjectsArriveInTheirRows() = start.copy(sheet = LauncherSheet.Projects).let { open ->
        assertEquals(none, home(open.copy(projects = open.projects.map { it.copy(branch = null) }), open))
    }

    @Test
    fun theBranchesOfTheProjectsArriveInTheirRowsInLargeText() = start.copy(sheet = LauncherSheet.Projects).let { open ->
        assertEquals(none, home(open.copy(projects = open.projects.map { it.copy(branch = null) }), open, textScale = 2f))
    }

    @Test
    fun theBranchOfANewChatArrivesBesideTheProject() = assertEquals(none, home(start.copy(workspace = null), start))

    @Test
    fun theConnectorsOfANewChatArriveBesideTheProject() = assertEquals(none, home(start, start.copy(connectors = listOf(LauncherConnector("a", "Linear"), LauncherConnector("b", "GitHub")))))

    /** Stop comes beside Send, which leaves the field less room; what is written in it stays. */
    private fun chat(from: ComposerUiState, to: ComposerUiState) = composeRule.shiftsBetween(from, to, except = { it == "composer-input" }) { ComposerScreen(it, onEvent = {}) }

    @Test
    fun theContextArrivesOnTheModel() = assertEquals(none, chat(PickerFakes.idle, PickerFakes.idle.copy(context = PickerFakes.context)))

    @Test
    fun aTurnThatStartsMovesNothingInTheComposer() = assertEquals(none, chat(PickerFakes.idle, PickerFakes.working))

    @Test
    fun aQueuedMessageMovesNothingInTheComposer() = assertEquals(none, chat(PickerFakes.working, PickerFakes.working.copy(queue = ComposerFakes.composerQueue.queue)))

    /** The line of the context makes the list shorter at its end, and nothing in it moves. */
    @Test
    fun theModelSheetStaysWhenItsAccountAndContextArrive() = assertEquals(
        listOf("picker-models: 76 shorter"),
        chat(PickerFakes.agentPicker.copy(context = null, picker = PickerFakes.agentPicker.picker.copy(account = AccountUse("Account", "Reading how much is left\u2026"))), PickerFakes.agentPicker),
    )

    @Test
    fun anotherTabOfTheWorkSheetLeavesTheTabsUnderTheFinger() {
        composeRule.setContent { TroupeTheme(reducedMotion = true) { ChatWorkScreen(WorkFakes.chatWorking.state, onEvent = {}, initialSheet = WorkTab.Changes) {} } }
        assertEquals(none, composeRule.shiftsWhen(stays = "Close") { composeRule.onNode(hasText("Background", substring = true) and hasClickAction()).performClick() })
        assertEquals(none, composeRule.shiftsWhen(stays = "Close") { composeRule.onNode(hasText("Subagents", substring = true) and hasClickAction()).performClick() })
    }
}
