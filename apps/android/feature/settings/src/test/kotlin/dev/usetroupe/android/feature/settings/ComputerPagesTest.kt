package dev.usetroupe.android.feature.settings

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.LocalProjectLooks
import dev.usetroupe.android.core.design.ProjectLook
import dev.usetroupe.android.core.design.ProjectLooks
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.settings.projects.ProjectRename
import dev.usetroupe.android.feature.settings.projects.ProjectScreen
import dev.usetroupe.android.feature.settings.projects.ProjectsEvent
import dev.usetroupe.android.feature.settings.projects.ProjectsScreen
import dev.usetroupe.android.feature.settings.projects.ProjectsUiState
import dev.usetroupe.android.feature.settings.projects.SettingsProject
import dev.usetroupe.android.feature.settings.skills.SettingsSkill
import dev.usetroupe.android.feature.settings.skills.SkillsEvent
import dev.usetroupe.android.feature.settings.skills.SkillsList
import dev.usetroupe.android.feature.settings.skills.SkillsScreen
import dev.usetroupe.android.feature.settings.skills.SkillsUiState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Projects and Skills, the two pages of the computer that Settings has itself. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ComputerPagesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val studio = SettingsComputer("a", "Studio", ComputerStatus.Online, inUse = true)
    private val watched = studio.copy(watch = WatchOnly(ask = SettingsCopy.WATCH_ASK))

    private val web = SettingsProject("p-web", "troupe-web", "/home/octo/work/troupe-web", isDefault = true)
    private val loose = SettingsProject("p-notes", "Loose notes", path = null)
    private val projects = listOf(
        web,
        SettingsProject("p-api", "billing-api", "/home/octo/work/billing-api"),
        SettingsProject("p-long", "customer-portal-redesign-second-attempt", "/home/octo/work/clients/a-client-with-a-long-name/customer-portal-redesign-second-attempt"),
        loose,
    )

    private val skills = SkillsList.Ready(
        projectName = "troupe-web",
        project = listOf(SettingsSkill("release-notes", "Write the release notes from the merged pull requests.", "/home/octo/work/troupe-web/.agents/skills/release-notes/SKILL.md")),
        global = listOf(
            SettingsSkill("code-review", "Review the current diff for correctness bugs, then list them with the file and the line of each one.", "/home/octo/.agents/skills/code-review/SKILL.md"),
            SettingsSkill("dataviz", "Draw a chart that reads as one system with the rest of the page.", "/home/octo/.agents/skills/dataviz/SKILL.md"),
            SettingsSkill("quiet", "", "/home/octo/.agents/skills/quiet/SKILL.md"),
        ),
    )

    private val projectEvents = mutableListOf<ProjectsEvent>()
    private val skillEvents = mutableListOf<SkillsEvent>()

    private fun draw(dark: Boolean = true, textScale: Float = 1f, content: @Composable () -> Unit) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale), LocalProjectLooks provides SomeIcons) {
                TroupeTheme(dark = dark, reducedMotion = true, content = content)
            }
        }
        SomeIcons.drawn(composeRule)
    }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    private fun projectPage(project: SettingsProject, state: ProjectsUiState = ProjectsUiState(studio, projects), dark: Boolean = true) =
        draw(dark) { ProjectScreen(state, project, onBack = {}, onAskForAccess = {}) { projectEvents += it } }

    private fun skillsPage(state: SkillsUiState = SkillsUiState(studio, list = skills), dark: Boolean = true, textScale: Float = 1f) =
        draw(dark, textScale) { SkillsScreen(state, onBack = {}) { skillEvents += it } }

    @Test
    fun everyProjectHasItsFolderAndTheDefaultSaysSo() {
        val opened = mutableListOf<String>()
        draw { ProjectsScreen(ProjectsUiState(studio, projects), onBack = {}, onOpen = { opened += it }, onAskForAccess = {}) }
        shot("s-projects_dark")
        composeRule.onNodeWithText("Default").assertExists()
        composeRule.onNodeWithText("/home/octo/work/billing-api").performClick()
        assertEquals(listOf("p-api"), opened)
    }

    @Test
    fun aProjectWithAnIconShowsItAndOneWithoutItsLetter() {
        draw { ProjectsScreen(ProjectsUiState(studio, projects), onBack = {}, onOpen = {}, onAskForAccess = {}) }
        assertTrue(SomeIcons.on(composeRule.onNode(hasText("troupe-web") and hasClickAction())) > 1_000)
        assertEquals(0, SomeIcons.on(composeRule.onNode(hasText("billing-api") and hasClickAction())))
    }

    @Test
    fun projectsLightOnAPhoneThatCanOnlyWatch() {
        var asked = 0
        draw(dark = false) { ProjectsScreen(ProjectsUiState(watched, projects), onBack = {}, onOpen = {}, onAskForAccess = { asked++ }) }
        composeRule.onNodeWithText("Ask for access").performClick()
        assertEquals(1, asked)
        shot("s-projects_watch_light")
    }

    @Test
    fun projectsAtTwiceTheTextSize() {
        draw(textScale = 2f) { ProjectsScreen(ProjectsUiState(studio, projects), onBack = {}, onOpen = {}, onAskForAccess = {}) }
        shot("s-projects_200_dark")
    }

    @Test
    fun noProjectsSaysWhereToOpenOneAndAnUnknownListSaysNothing() {
        var state by mutableStateOf(ProjectsUiState(studio, projects = null))
        draw { ProjectsScreen(state, onBack = {}, onOpen = {}, onAskForAccess = {}) }
        composeRule.onNodeWithText("No projects yet. Open a folder in Troupe on Studio.").assertDoesNotExist()
        state = ProjectsUiState(studio, emptyList())
        composeRule.onNodeWithText("No projects yet. Open a folder in Troupe on Studio.").assertExists()
        shot("s-projects_none_dark")
    }

    @Test
    fun aListOfFiveHundredProjectsScrollsToItsEnd() {
        val many = List(500) { SettingsProject("p$it", "project-$it", "/src/project-$it") }
        draw { ProjectsScreen(ProjectsUiState(studio, many), onBack = {}, onOpen = {}, onAskForAccess = {}) }
        composeRule.onNode(hasScrollToNodeAction()).performScrollToNode(hasText("project-499"))
        composeRule.onNodeWithText("project-499").assertExists()
    }

    @Test
    fun aProjectIsRenamedAndMadeTheDefault() {
        projectPage(projects[2])
        shot("s-project_dark")
        composeRule.onNodeWithText("Name").performClick()
        composeRule.onNodeWithText("Make this the default project").performClick()
        assertEquals(listOf(ProjectsEvent.StartRename("p-long"), ProjectsEvent.MakeDefault("p-long")), projectEvents)
    }

    @Test
    fun theDefaultProjectLight() {
        projectPage(web, dark = false)
        composeRule.onNodeWithText("Default project").assertExists()
        composeRule.onNodeWithText("Make this the default project").assertDoesNotExist()
        shot("s-project_default_light")
    }

    @Test
    fun aProjectWithoutAFolderCannotBeTheDefault() {
        projectPage(loose)
        composeRule.onNodeWithText("None").assertExists()
        composeRule.onNodeWithText("Make this the default project").assertDoesNotExist()
    }

    @Test
    fun aPhoneThatCanOnlyWatchReadsTheProject() {
        projectPage(projects[1], ProjectsUiState(watched, projects))
        composeRule.onNodeWithText("Name").assertHasNoClickAction()
        composeRule.onNodeWithText("Make this the default project").assertDoesNotExist()
        shot("s-project_watch_dark")
    }

    @Test
    fun aRefusedNameStaysInTheSheetWithTheReason() {
        projectPage(web, ProjectsUiState(studio, projects, ProjectRename("p-web", "troupe-web2", error = "A project with this name exists.")))
        composeRule.onNodeWithText("A project with this name exists.").assertExists()
        shot("s-project_rename_dark")
        composeRule.onNodeWithText("Save").performClick()
        assertEquals(listOf<ProjectsEvent>(ProjectsEvent.SaveRename), projectEvents)
    }

    @Test
    fun skillsOfTheProjectComeBeforeTheOnesEverywhere() {
        skillsPage()
        shot("s-skills_dark")
        composeRule.onNodeWithText("Only in troupe-web").assertExists()
        composeRule.onNodeWithText("In every project").assertExists()
        composeRule.onNodeWithContentDescription("Search skills").performTextInput("chart")
        assertEquals(listOf<SkillsEvent>(SkillsEvent.Filter("chart")), skillEvents)
    }

    @Test
    fun aSkillOpensWithAllItsWordsAndItsFile() {
        skillsPage()
        composeRule.onNodeWithText("code-review").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("/home/octo/.agents/skills/code-review/SKILL.md").assertExists()
        shot("s-skill_dark")
    }

    @Test
    fun theFilterLooksInNamesAndDescriptions() {
        skillsPage(SkillsUiState(studio, "CHART", skills), dark = false)
        composeRule.onNodeWithText("dataviz").assertExists()
        composeRule.onNodeWithText("code-review").assertDoesNotExist()
        composeRule.onNodeWithText("Only in troupe-web").assertDoesNotExist()
        shot("s-skills_filter_light")
    }

    @Test
    fun aFilterThatFitsNothingSaysSo() {
        skillsPage(SkillsUiState(studio, "zebra", skills))
        composeRule.onNodeWithText("No skill matches \"zebra\".").assertExists()
        shot("s-skills_no_match_dark")
    }

    @Test
    fun noSkillsSaysWhereAgentsFindThem() {
        skillsPage(SkillsUiState(studio, list = SkillsList.Ready("troupe-web", emptyList(), emptyList())))
        composeRule.onNodeWithText("No skills yet.", substring = true).assertExists()
        composeRule.onNodeWithContentDescription("Search skills").assertDoesNotExist()
        shot("s-skills_none_dark")
    }

    @Test
    fun skillsThatCouldNotBeReadCanBeTriedAgain() {
        skillsPage(SkillsUiState(studio, list = SkillsList.Failed))
        shot("s-skills_failed_dark")
        composeRule.onNodeWithText("Try again").performClick()
        assertEquals(listOf<SkillsEvent>(SkillsEvent.Retry), skillEvents)
    }

    @Test
    fun skillsAtTwiceTheTextSize() {
        skillsPage(textScale = 2f)
        shot("s-skills_200_dark")
    }
}

/** An icon for one project; the others have their letter, one in the colour somebody picked. */
private object SomeIcons : ProjectLooks {
    val ORANGE = Color(0xFFFF6600)

    @Composable
    override fun of(projectId: String) = when (projectId) {
        "p-web" -> ProjectLook(
            "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'><rect width='32' height='32' fill='#ff6600'/><circle cx='16' cy='16' r='7' fill='#fff'/></svg>",
        )
        "p-api" -> ProjectLook(color = "green")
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
