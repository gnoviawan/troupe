package dev.usetroupe.android.feature.settings

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class SettingsScreenTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<SettingsEvent>()

    private val signedIn = SettingsUiState(
        signedIn = true,
        connectLogin = "octo",
        computers = listOf(
            SettingsComputer("a", "Studio", ComputerStatus.Online, inUse = true),
            SettingsComputer("b", "Laptop", ComputerStatus.Offline),
        ),
        project = SettingsProject("p", "troupe-web", "/home/gn/work/troupe-web"),
        theme = ThemeChoice.System,
        dictationLanguage = "Indonesian",
        cards = false,
        version = "0.1.0",
        build = "1042",
    )

    private fun show(state: SettingsUiState = signedIn, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                SettingsScreen(state) { events += it }
            }
        }
    }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    @Test
    fun everyGroupIsOnThePageInTheMockupOrder() {
        show()
        shot("b-settings_dark")
        listOf(
            "Account",
            "octo",
            SettingsCopy.SIGNED_IN,
            "Computers",
            "Studio",
            "Laptop",
            "Project",
            "troupe-web",
            "Appearance",
            "System",
            SettingsCopy.DICTATION,
            "Indonesian",
            "Chats",
            SettingsCopy.CARDS,
            SettingsCopy.CARDS_NOTE,
            "Notifications",
            SettingsCopy.NOTIFY_NEEDS_YOU,
            SettingsCopy.NOTIFICATIONS_OFF,
            "Advanced",
            SettingsCopy.ALLOW_CLEARTEXT,
            "About",
            "Version 0.1.0",
            "Build 1042",
            SettingsCopy.REPORT_BUG,
            SettingsCopy.LOGS,
            SettingsCopy.COPY_CONNECTION_LOG,
        ).forEach { composeRule.onNodeWithText(it).performScrollTo() }
        shot("b-settings_bottom_dark")
    }

    @Test
    fun theLightThemeDrawsTheSamePage() {
        show(dark = false)
        shot("b-settings_light")
    }

    @Test
    fun aPairedOnlyPhoneSaysItIsNotSignedIn() {
        show(signedIn.copy(signedIn = false, connectLogin = null, computers = emptyList(), project = null))
        composeRule.onNodeWithText(SettingsCopy.NOT_SIGNED_IN).assertExists()
        composeRule.onNodeWithText(SettingsCopy.NO_COMPUTERS).assertExists()
        shot("b-settings_paired_only_dark")
    }

    @Test
    fun theThemeIsAThreeWaySegment() {
        show()
        composeRule.onNodeWithText("System").assertIsSelected()
        composeRule.onNodeWithText("Light").performClick()
        composeRule.onNodeWithText("Dark").performClick()

        assertEquals(listOf(SettingsEvent.SetTheme(ThemeChoice.Light), SettingsEvent.SetTheme(ThemeChoice.Dark)), events)
    }

    @Test
    fun theDictationRowOpensTheLanguageSheetAndIsGoneWithoutARecognizer() {
        var state by mutableStateOf(signedIn)
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { SettingsScreen(state) { events += it } } }
        composeRule.onNodeWithText("Indonesian", substring = true).performScrollTo().performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.OpenDictationLanguage), events)
        state = signedIn.copy(dictationLanguage = null)
        composeRule.onNodeWithText(SettingsCopy.DICTATION).assertDoesNotExist()
    }

    @Test
    fun cardsInRepliesIsASwitchOfTheComputerAndSaysWhenItWasNotSaved() {
        var state by mutableStateOf(signedIn)
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { SettingsScreen(state) { events += it } } }
        composeRule.onNodeWithText(SettingsCopy.CARDS).performScrollTo().assertIsOff().performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.SetCards(true)), events)
        state = signedIn.copy(cardsNotSaved = true)
        composeRule.onNodeWithText(SettingsCopy.CARDS_NOT_SAVED).assertExists()
        shot("cards-setting-not-saved_dark")
        state = signedIn.copy(cards = null)
        composeRule.onNodeWithText(SettingsCopy.CARDS).assertDoesNotExist()
    }

    @Test
    fun notificationsStayOffAndDisabledUntilPushExists() {
        show()
        composeRule.onNodeWithText(SettingsCopy.NOTIFY_NEEDS_YOU).performScrollTo().assertIsOff().assertIsNotEnabled()
        composeRule.onNodeWithText(SettingsCopy.NOTIFY_NEEDS_YOU).performClick()
        assertEquals(emptyList<SettingsEvent>(), events)
    }

    @Test
    fun theCleartextSwitchToggles() {
        var state by mutableStateOf(signedIn)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                SettingsScreen(state) { event ->
                    events += event
                    if (event is SettingsEvent.AllowCleartextDirect) state = state.copy(allowCleartextDirect = event.allowed)
                }
            }
        }
        val row = composeRule.onNodeWithText(SettingsCopy.ALLOW_CLEARTEXT, substring = true).performScrollTo()
        row.assertIsOff()
        row.performClick()
        row.assertIsOn()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.AllowCleartextDirect(true)), events)
    }

    @Test
    fun aComputerRowOpensComputers() {
        show()
        composeRule.onNodeWithText("Laptop").performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.OpenComputers), events)
    }

    @Test
    fun signOutAsksFirst() {
        show()
        composeRule.onNodeWithText(SettingsCopy.SIGN_OUT).performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText(SettingsCopy.SIGN_OUT_CONFIRM_TITLE).assertExists()
        shot("b-settings_sign_out_confirm_dark")
        assertEquals(emptyList<SettingsEvent>(), events)

        composeRule.onAllNodesWithText(SettingsCopy.SIGN_OUT).onLast().performClick()

        assertEquals(listOf<SettingsEvent>(SettingsEvent.SignOut), events)
    }

    @Test
    fun projectRenameEditsInPlace() {
        show(signedIn.copy(projectRename = ProjectRename("troupe-web2", error = "project not found")))
        composeRule.onNodeWithText("project not found").performScrollTo()
        shot("b-settings_project_rename_dark")
        composeRule.onNodeWithText(SettingsCopy.SAVE).performClick()
        composeRule.onNodeWithText(SettingsCopy.CANCEL).performClick()
        assertEquals(listOf(SettingsEvent.SaveProjectRename, SettingsEvent.CancelProjectRename), events)
    }

    @Test
    fun copyReportAndBackAreEvents() {
        show(signedIn.copy(logCopied = true))
        composeRule.onNodeWithText(SettingsCopy.COPIED).performScrollTo()
        composeRule.onNodeWithText(SettingsCopy.COPY_CONNECTION_LOG).performClick()
        composeRule.onNodeWithText(SettingsCopy.REPORT_BUG).performScrollTo().performClick()
        composeRule.onNodeWithContentDescription(SettingsCopy.BACK).performClick()

        assertEquals(listOf(SettingsEvent.CopyConnectionLog, SettingsEvent.OpenBugReport, SettingsEvent.Back), events)
    }

    @Test
    fun theReportSheetWritesThenSends() {
        show(signedIn.copy(bugReport = BugReportUi(title = "Chat froze", description = "After a long turn")))
        composeRule.waitForIdle()
        shot("b-settings_report_bug_dark")
        composeRule.onNodeWithText(SettingsCopy.BUG_SEND).performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.SubmitBugReport), events)
    }

    @Test
    fun aFiledReportOffersTheIssue() {
        show(signedIn.copy(bugReport = BugReportUi(title = "Chat froze", stage = BugReportStage.Filed("https://github.com/o/r/issues/1"))))
        composeRule.waitForIdle()
        shot("b-settings_report_bug_filed_dark")
        composeRule.onNodeWithText(SettingsCopy.BUG_OPEN_ISSUE).performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.OpenFiledIssue), events)
    }

    @Test
    fun aReportTheComputerCouldNotFileSaysItWasCopied() {
        show(signedIn.copy(bugReport = BugReportUi(title = "x", stage = BugReportStage.CopiedInstead("gh is not signed in"))))
        composeRule.waitForIdle()
        composeRule.onNodeWithText(SettingsCopy.BUG_COPIED).assertExists()
        shot("b-settings_report_bug_copied_dark")
    }
}
