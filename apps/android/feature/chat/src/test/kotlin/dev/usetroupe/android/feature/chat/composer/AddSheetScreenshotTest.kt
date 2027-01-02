package dev.usetroupe.android.feature.chat.composer

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.connectors.ConnectorFakes
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The Add sheet and its pages in each state (`p-add`, `p-mention`, `p-skills`, `p-tools`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class AddSheetScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<AssistEvent>()
    private val sources = mutableListOf<AttachSource>()
    private var asked = 0
    private var dismissed = 0

    private fun photo(color: Long) = RecentPhoto(
        id = "content://media/external/images/media/$color",
        thumbnail = Bitmap.createBitmap(76, 76, Bitmap.Config.ARGB_8888).apply { eraseColor(color.toInt()) }.asImageBitmap(),
    )

    private val photos = listOf(photo(0xFF1F2937), photo(0xFFF3E9D2), photo(0xFF3B1D2A), photo(0xFF14532D), photo(0xFF0C4A6E))

    private fun sheet(assist: ComposerAssist, recent: RecentPhotos = RecentPhotos.Shown(photos), attached: Set<String> = emptySet(), dark: Boolean = true) =
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                    AddToChatSheet(
                        visible = true,
                        enabled = true,
                        assist = assist,
                        attached = attached,
                        onDismiss = { dismissed++ },
                        onPick = { sources += it },
                        onAssist = { events += it },
                        recent = RecentPhotoSource(recent, allow = { asked++ }, toggle = { _, _ -> }),
                    )
                }
            }
        }

    private fun capture(name: String) {
        // The logos of the connectors are drawn off the main thread.
        repeat(3) {
            Thread.sleep(100)
            composeRule.waitForIdle()
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/add/$name.png")
    }

    private fun picture(name: String, assist: ComposerAssist = ConnectorFakes.add, recent: RecentPhotos = RecentPhotos.Shown(photos), attached: Set<String> = emptySet(), dark: Boolean = true) {
        sheet(assist, recent, attached, dark)
        capture(name)
    }

    private fun says(vararg lines: String) = lines.forEach { composeRule.onNodeWithText(it).assertIsDisplayed() }

    @Test fun add() = picture("p-add")

    @Test fun addLight() = picture("p-add-light", dark = false)

    @Test
    fun addPicked() {
        picture("p-add-picked", attached = setOf(photos[0].id, photos[2].id))
        composeRule.onNodeWithText("Add 2 photos").performClick()
        assertEquals(1, dismissed)
    }

    @Test
    fun addWithoutPhotoAccess() {
        picture("p-add-no-access", recent = RecentPhotos.NeedsAccess())
        assertEquals(0, asked)
        says("Take a photo", "Your phone asks if Troupe may see them.")
        composeRule.onNodeWithText("Show recent photos here").performClick()
        assertEquals(1, asked)
    }

    @Test
    fun addWithPhotosOff() {
        picture("p-add-blocked", recent = RecentPhotos.NeedsAccess(blocked = true))
        says("Photos are off for Troupe. Turn them on in the settings of this phone.")
    }

    @Test
    fun addWithSomePhotos() {
        picture("p-add-partial", recent = RecentPhotos.Shown(photos.take(2), partial = true))
        composeRule.onNodeWithContentDescription("Choose more photos to show").performClick()
        assertEquals(1, asked)
    }

    @Test fun addWithoutPhotos() = picture("p-add-empty", recent = RecentPhotos.Shown(emptyList()))

    @Test
    fun everyRowDoesOneThing() {
        sheet(MenuFakes.add)
        listOf("attach-camera", "attach-photo", "attach-file").forEach { composeRule.onNodeWithTag(it).performClick() }
        listOf("attach-mention", "attach-skills", "attach-tools").forEach { composeRule.onNodeWithTag(it).performClick() }
        assertEquals(listOf(AttachSource.Camera, AttachSource.Photo, AttachSource.File), sources)
        assertEquals(listOf(AddPage.Mention, AddPage.Skills, AddPage.Tools).map(AssistEvent::OpenPage), events)
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi", fontScale = 2f)
    fun addAtTwiceTheText() = picture("p-add-200", MenuFakes.addLong)

    @Test fun mention() = picture("p-mention", MenuFakes.page(AddPage.Mention))

    @Test fun mentionLight() = picture("p-mention-light", MenuFakes.page(AddPage.Mention), dark = false)

    @Test
    fun mentionSearch() {
        picture("p-mention-search", MenuFakes.addMentionFound)
        composeRule.onNodeWithText("login-form.tsx").performClick()
        composeRule.onNodeWithText("Fix the flaky login test").performClick()
        assertEquals("src/auth/login-form.tsx", (events[0] as AssistEvent.PickFile).mention.path)
        assertEquals("s-login", (events[1] as AssistEvent.PickChat).mention.id)
    }

    @Test fun mentionSearching() = picture("p-mention-searching", MenuFakes.page(AddPage.Mention, "login"))

    @Test
    fun mentionNothingFound() {
        picture("p-mention-nothing", MenuFakes.page(AddPage.Mention, "zzq").copy(files = FileSearch.Done("zzq", emptyList())))
        says("No files match “zzq”")
    }

    @Test
    fun mentionFailed() {
        picture("p-mention-failed", MenuFakes.page(AddPage.Mention, "login").copy(files = FileSearch.Failed("login", AssistFailure.Failed)))
        composeRule.onNodeWithText("Try again").performClick()
        assertEquals(listOf<AssistEvent>(AssistEvent.RetrySearch), events)
    }

    @Test
    fun mentionWithoutProject() {
        val quick = MenuFakes.add.copy(projectName = null, canMention = false, canPickProject = true, changed = emptyList())
        picture("p-mention-no-project", MenuFakes.page(AddPage.Mention, of = quick))
        says("No project folder to search", "Search chats", "Rate limit the upload route")
        composeRule.onNodeWithText("Pick a project").performClick()
        assertEquals(listOf<AssistEvent>(AssistEvent.PickProject), events)
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi", fontScale = 2f)
    fun mentionAtTwiceTheText() = picture("p-mention-200", MenuFakes.page(AddPage.Mention, of = MenuFakes.addLong))

    @Test fun skills() = picture("p-skills", MenuFakes.page(AddPage.Skills))

    @Test fun skillsLight() = picture("p-skills-light", MenuFakes.page(AddPage.Skills), dark = false)

    /** The commands come from the agent, so they stay when the computer cannot list skills. */
    @Test
    fun skillsOnAnOlderComputer() {
        picture("p-skills-older-computer", MenuFakes.page(AddPage.Skills).copy(skills = emptyList(), skillsFailure = AssistFailure.HostTooOld))
        says("/compact", "Update Troupe on this computer to see skills here")
    }

    @Test
    fun skillsFailed() {
        picture("p-skills-failed", MenuFakes.page(AddPage.Skills).copy(skills = emptyList(), skillsFailure = AssistFailure.Failed))
        says("/compact", "Couldn't load skills")
        composeRule.onNodeWithText("Try again").performClick()
        assertEquals(listOf<AssistEvent>(AssistEvent.RetrySkills), events)
    }

    @Test fun tools() = picture("p-tools", MenuFakes.page(AddPage.Tools))

    @Test fun toolsLight() = picture("p-tools-light", MenuFakes.page(AddPage.Tools), dark = false)

    @Test
    fun aToolGoesIntoTheMessage() {
        sheet(MenuFakes.page(AddPage.Tools))
        composeRule.onNodeWithText("Computer Use").performClick()
        assertEquals("comu", (events.single() as AssistEvent.PickTool).tool.id)
    }
}
