package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.LocalProjectLooks
import dev.usetroupe.android.core.design.ProjectLook
import dev.usetroupe.android.core.design.ProjectLooks
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The sheets behind the project chip and the branch chip: what they send, and how they look (`c-branch`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class PlaceSheetsTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val home = PickerFakes.newChat.copy(
        computerName = "Studio",
        projects = listOf(
            LauncherProject("p1", "troupe-web", branch = "main"),
            LauncherProject("p2", "billing-api", branch = "feat/invoices"),
            LauncherProject("p3", "notes"),
        ),
        workspace = LauncherWorkspace(
            branch = "main",
            bases = listOf("main", "dev", "feat/login"),
            proposedBranch = "chat/1a2b3c4d",
            worktrees = listOf(
                LauncherWorktree("/w/login", "login-fix", "fix/login", usedBy = "Fix the flaky login test"),
                LauncherWorktree("/w/docs", "docs", "docs/setup"),
                LauncherWorktree("/else/old", "old", "old", disabledReason = LauncherWorkspace.OUTSIDE),
            ),
        ),
    )
    private val shown = mutableStateOf(home)
    private val events = mutableListOf<LauncherEvent>()

    private fun show(
        state: LauncherUiState,
        dark: Boolean = true,
        fontScale: Float = 1f,
        setContent: (@Composable () -> Unit) -> Unit = composeRule::setContent,
    ) {
        shown.value = state
        setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale), LocalProjectLooks provides SomeIcons) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                        HomePage(shown.value, onEvent = {
                            events += it
                            shown.value = shown.value.reduce(it)
                        })
                    }
                }
            }
        }
    }

    private fun capture(name: String) {
        SomeIcons.drawn(composeRule)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/place/$name.png")
    }

    private val projects get() = home.copy(sheet = LauncherSheet.Projects)
    private val branch get() = home.copy(sheet = LauncherSheet.Workspace)

    @Test
    fun theProjectChipOpensTheProjectsAndQuickChat() {
        show(home)
        composeRule.onNodeWithTag("launcher-project").performClick()
        composeRule.onNodeWithText("Start in").assertExists()
        composeRule.onNodeWithText("feat/invoices", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("Quick chat").performClick()
        assertEquals(listOf(LauncherEvent.OpenProjects, LauncherEvent.PickProject(null)), events)
        assertNull(shown.value.sheet)
    }

    @Test
    fun theBranchChipOpensThePlacesOfTheProject() {
        show(home)
        composeRule.onNodeWithTag("launcher-branch").performClick()
        composeRule.onNodeWithText("main, in the project folder").assertIsSelected()
        composeRule.onNodeWithText("old").assertIsNotEnabled()
        composeRule.onNodeWithText("Used by Fix the flaky login test", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("login-fix").performClick()
        assertEquals("fix/login", shown.value.branchLabel)
    }

    @Test
    fun aNewWorktreeTakesAnotherNameAndBase() {
        show(branch)
        composeRule.onNodeWithContentDescription("Name and base of the new worktree").performClick()
        composeRule.onNodeWithContentDescription("Branch name, chat/1a2b3c4d when left empty").performTextInput("Fix login")
        composeRule.onNodeWithText("The branch will be ${home.workspace!!.copy(typedBranch = "Fix login").newBranch}").assertExists()
        composeRule.onNodeWithText("dev").performClick()
        capture("new-worktree-typed")
        composeRule.onNodeWithText("Use new worktree").performClick()
        val workspace = shown.value.workspace!!
        assertEquals(WorkspaceMode.New, workspace.mode)
        assertEquals("dev", workspace.baseBranch)
        assertEquals("Fix login", workspace.typedBranch)
        assertNull(shown.value.sheet)
    }

    @Test
    fun aRotationStaysOnThePageOfTheNewWorktree() {
        val restoration = StateRestorationTester(composeRule)
        show(branch, setContent = restoration::setContent)
        composeRule.onNodeWithContentDescription("Name and base of the new worktree").performClick()
        composeRule.onNodeWithContentDescription("Branch name, chat/1a2b3c4d when left empty").performTextInput("fix-login")
        restoration.emulateSavedInstanceStateRestore()
        composeRule.onNodeWithText("Start from").assertExists()
        composeRule.onNodeWithText("fix-login").assertExists()

        composeRule.onNodeWithText("Use new worktree").performClick()
        assertNull(shown.value.sheet)
        // The sheet has to be seen closed: opened again in the same frame, it never was.
        composeRule.onNodeWithText("Use new worktree").assertDoesNotExist()
        shown.value = shown.value.copy(sheet = LauncherSheet.Workspace)
        composeRule.onNodeWithText("Work on").assertExists()
    }

    @Test
    fun aNewWorktreeIsOneTapAway() {
        show(branch)
        composeRule.onNodeWithText("New worktree from main").performClick()
        assertEquals(listOf<LauncherEvent>(LauncherEvent.UseNewWorktree), events)
        assertEquals("New worktree", shown.value.branchLabel)
    }

    @Test
    fun aPhoneThatMayOnlyLookIsToldWhyItMakesNone() {
        show(branch.copy(workspace = home.workspace!!.copy(disabledReasons = mapOf(WorkspaceMode.New to "Messages are off on this phone"))))
        composeRule.onNodeWithText("Messages are off on this phone", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("New worktree from main").assertIsNotEnabled()
        composeRule.onNodeWithContentDescription("Name and base of the new worktree").assertDoesNotExist()
        capture("work-on-view-only")
    }

    @Test
    fun manyWorktreesCanBeSearched() {
        val many = List(60) { LauncherWorktree("/w/$it", "task-$it", "chat/$it") }
        show(branch.copy(workspace = home.workspace!!.copy(worktrees = many)))
        composeRule.onNodeWithText("20 more. Type to find one.").assertExists()
        composeRule.onNodeWithContentDescription("Find a worktree").performTextInput("chat/57")
        composeRule.onNodeWithText("task-1").assertDoesNotExist()
        composeRule.onNodeWithText("task-57").performClick()
        assertEquals("/w/57", shown.value.workspace?.worktree?.path)
    }

    @Test
    fun aProjectWithAnIconShowsItAndOneWithoutItsLetter() {
        show(projects)
        SomeIcons.drawn(composeRule)
        assertTrue(SomeIcons.on(composeRule.onNode(hasText("feat/invoices") and hasClickAction())) > 1_000)
        assertEquals(0, SomeIcons.on(composeRule.onNode(hasText("notes") and hasClickAction())))
    }

    @Test fun startIn() = picture("start-in", projects)

    @Test fun startInLight() = picture("start-in-light", projects, dark = false)

    @Test fun startInWithoutProjects() = picture("start-in-no-projects", projects.copy(projects = emptyList(), projectId = null, projectName = null, workspace = null))

    @Test fun workOn() = picture("work-on", branch)

    @Test fun workOnLight() = picture("work-on-light", branch, dark = false)

    @Test fun workOnLargeText() = picture("work-on-large-text", branch, fontScale = 1.6f)

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun workOnNarrow() = picture("work-on-narrow", branch)

    @Test fun homeOpen() = picture("home-open", home)

    @Test fun withoutGit() = picture("home-without-git", home.copy(workspace = null))

    @Test fun worktreeFailed() = picture("home-worktree-failed", failed)

    @Test fun worktreeFailedLight() = picture("home-worktree-failed-light", failed, dark = false)

    private val failed
        get() = home.copy(
            workspace = home.workspace!!.copy(mode = WorkspaceMode.New),
            banner = LauncherBanner.setupFailed("Claude Code", "Could not start", "Worktree creation failed: the disk is full"),
        )

    @Test
    fun newWorktreeLight() {
        show(branch, dark = false)
        composeRule.onNodeWithContentDescription("Name and base of the new worktree").performClick()
        capture("new-worktree-light")
    }

    private fun picture(name: String, state: LauncherUiState, dark: Boolean = true, fontScale: Float = 1f) {
        show(state, dark, fontScale)
        capture(name)
    }
}

/** An icon for one project; the others have their letter, one in the colour somebody picked. */
private object SomeIcons : ProjectLooks {
    val ORANGE = Color(0xFFFF6600)

    @Composable
    override fun of(projectId: String) = when (projectId) {
        "p2" -> ProjectLook(
            "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'><rect width='32' height='32' fill='#ff6600'/><circle cx='16' cy='16' r='7' fill='#fff'/></svg>",
        )
        "p3" -> ProjectLook(color = "green")
        else -> ProjectLook()
    }

    /** It is drawn off the main thread. */
    fun drawn(rule: ComposeTestRule) = repeat(3) {
        rule.waitForIdle()
        Thread.sleep(100)
    }

    fun on(row: SemanticsNodeInteraction): Int {
        val pixels = row.captureToImage().toPixelMap()
        return (0 until pixels.height).sumOf { y -> (0 until pixels.width).count { x -> pixels[x, y] == ORANGE } }
    }
}
