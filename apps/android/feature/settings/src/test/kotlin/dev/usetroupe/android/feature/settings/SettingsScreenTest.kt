package dev.usetroupe.android.feature.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertHasNoClickAction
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
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

    private val studio = SettingsComputer("a", "Studio", ComputerStatus.Online, inUse = true)

    private val ready = SettingsUiState(
        signedIn = true,
        connectLogin = "octo",
        hasComputers = true,
        computer = studio,
        theme = ThemeChoice.System,
        dictationLanguage = "English",
        cards = true,
        version = "0.7.2",
        build = "1042",
    )

    /** Every row the page can have, in the words of the approved picture. */
    private val everyRow = mapOf(
        SettingsLink.Connectors to SettingsRow("4 on"),
        SettingsLink.Agents to SettingsRow("1 needs sign-in", needsYou = true),
        SettingsLink.Accounts to SettingsRow("71% used"),
        SettingsLink.Skills to SettingsRow("18"),
        SettingsLink.Subagents to SettingsRow("Up to 4"),
        SettingsLink.Projects to SettingsRow("4"),
        SettingsLink.Devices to SettingsRow("1 waiting", needsYou = true),
        SettingsLink.Notifications to SettingsRow("Needs you, failed"),
    )

    private fun draw(dark: Boolean = true, textScale: Float = 1f, content: @Composable () -> Unit) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = dark, reducedMotion = true, content = content)
            }
        }
        composeRule.waitForIdle()
    }

    private fun show(state: SettingsUiState = ready, rows: Map<SettingsLink, SettingsRow> = everyRow, dark: Boolean = true, textScale: Float = 1f) =
        draw(dark, textScale) { SettingsScreen(state, rows) { events += it } }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    @Test
    fun theComputerComesFirstThenThisPhoneThenHelp() {
        show()
        shot("s-root_dark")
        val words = listOf(
            "octo", "Signed in with GitHub",
            "Studio", "Connectors", "4 on", "Agents", "1 needs sign-in", "Accounts and usage", "71% used", "Skills", "18",
            "Subagents", "Up to 4", "Projects", "Devices", "1 waiting", "Cards in replies", "Charts and forms instead of plain text",
            "This phone", "Notifications", "Needs you, failed", "Appearance", "System", "Dictation", "English",
            "Help", "Report a bug", "About", "0.7.2",
        )
        val order = words.map { composeRule.onNodeWithText(it).fetchSemanticsNode() }.map { it.positionInRoot.y }
        assertEquals(order.sorted(), order)
    }

    @Test
    fun aScreenReaderHearsThatTheComputerIsOnlineAndNoLettersBeforeTheName() {
        show()
        composeRule.onNodeWithText("Studio").assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "Online"))
        composeRule.onNodeWithText("Online").assertDoesNotExist()
        composeRule.onNodeWithText("OC").assertDoesNotExist()
    }

    @Test
    fun theLightThemeDrawsTheSamePage() {
        show(dark = false)
        shot("s-root_light")
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xxhdpi")
    fun aNarrowPhoneKeepsLongNamesAndValuesApart() {
        show(ready.copy(computer = studio.copy(name = "A workstation with a rather long name in the back office"), connectLogin = "a-login-of-thirty-nine-characters-long-1"))
        shot("s-root_360_dark")
    }

    @Test
    fun atTwiceTheTextSizeEveryRowStillReads() {
        show(textScale = 2f)
        shot("s-root_200_dark")
        composeRule.onNodeWithText("0.7.2").performScrollTo()
        shot("s-root_200_bottom_dark")
    }

    @Test
    fun aValueThatIsNotKnownIsEmptyAndALinkWithoutAPageHasNoRow() {
        show(ready.copy(cards = null), rows = mapOf(SettingsLink.Skills to SettingsRow(), SettingsLink.Projects to SettingsRow("4")))
        shot("s-root_loading_dark")
        composeRule.onNodeWithText("Skills").performClick()
        composeRule.onNodeWithText("Cards in replies").assertHasNoClickAction()
        composeRule.onNodeWithText("Connectors").assertDoesNotExist()
        composeRule.onNodeWithText("Notifications").assertDoesNotExist()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.Open(SettingsLink.Skills)), events)
    }

    @Test
    fun everyRowOpensItsPage() {
        show()
        listOf("octo", "Studio", "Connectors", "Notifications", "About").forEach { composeRule.onNodeWithText(it).performScrollTo().performClick() }
        assertEquals(
            listOf(
                SettingsEvent.OpenAccount,
                SettingsEvent.OpenComputers,
                SettingsEvent.Open(SettingsLink.Connectors),
                SettingsEvent.Open(SettingsLink.Notifications),
                SettingsEvent.OpenAbout,
            ),
            events,
        )
    }

    @Test
    fun aPhoneThatCanOnlyWatchSaysWhyOnceAndAsks() {
        show(ready.copy(computer = studio.copy(watch = WatchOnly(ask = SettingsCopy.WATCH_ASK))))
        shot("s-root_watch_dark")
        composeRule.onNodeWithText("This phone can only watch.").assertExists()
        composeRule.onNodeWithText("Cards in replies").performScrollTo().assertIsOn().assertIsNotEnabled()
        composeRule.onNodeWithText("Ask for access").performScrollTo().performClick()
        composeRule.onNodeWithText("Connectors").performClick()
        assertEquals(listOf(SettingsEvent.AskForAccess, SettingsEvent.Open(SettingsLink.Connectors)), events)
    }

    @Test
    fun aWaitingRequestShowsTheCodeToCompare() {
        val waiting = WatchOnly("Approve this phone on Studio. Check that it shows the same code.", code = "418 207")
        assertFalse("the code stays out of logs", "418" in waiting.toString())
        show(ready.copy(computer = studio.copy(watch = waiting)))
        composeRule.onNodeWithText("418 207", substring = true).assertExists()
        composeRule.onNodeWithText("Ask for access").assertDoesNotExist()
        shot("s-root_watch_waiting_dark")
    }

    @Test
    fun theWatchCardAtTwiceTheTextSize() {
        show(ready.copy(computer = studio.copy(watch = WatchOnly(ask = SettingsCopy.WATCH_ASK))), textScale = 2f)
        shot("s-root_watch_200_dark")
    }

    /** The approved picture of a page of the computer on a phone that can only watch. */
    @Composable
    private fun WatchedPage() = SettingsPageFrame("Connectors", onBack = {}) {
        ComputerLead(studio, "Every agent here can use these. A change counts for the next chat you start.")
        WatchOnlyCard(WatchOnly(ask = SettingsCopy.WATCH_ASK)) {}
        listOf("Linear" to "mcp.linear.app", "GitHub" to "api.githubcopilot.com/mcp", "Sentry" to "mcp.sentry.dev", "Supabase" to "mcp.supabase.com", "Notion" to "mcp.notion.com", "Design files" to "npx design-files-mcp")
            .forEachIndexed { i, (name, address) -> SheetSwitchRow(name, i < 4, {}, subtitle = address, leading = { RowTile { Column {} } }, enabled = false) }
    }

    @Test
    fun aWatchedPageDark() {
        draw { WatchedPage() }
        shot("s-watch_dark")
    }

    @Test
    fun aWatchedPageLight() {
        draw(dark = false) { WatchedPage() }
        shot("s-watch_light")
    }

    @Test
    fun aComputerThatIsAwaySaysSoAndTakesNoChange() {
        show(ready.copy(computer = studio.copy(status = ComputerStatus.Offline)))
        composeRule.onNodeWithText("Offline", substring = true).assertExists()
        composeRule.onNodeWithText("Cards in replies").performScrollTo().assertIsNotEnabled()
        shot("s-root_offline_dark")
    }

    @Test
    fun withNoComputerThereAreThePhoneAndItsPlainLanSwitch() {
        show(ready.copy(signedIn = false, connectLogin = null, hasComputers = false, computer = null, cards = null))
        shot("s-root_no_computer_dark")
        composeRule.onNodeWithText("Not signed in").assertHasNoClickAction()
        composeRule.onNodeWithText("Connectors").assertDoesNotExist()
        composeRule.onNodeWithText("Cards in replies").assertDoesNotExist()
        composeRule.onNodeWithText("Allow plain LAN connections").assertIsOff().performClick()
        composeRule.onNodeWithText("Manage computers").performClick()
        assertEquals(listOf(SettingsEvent.AllowCleartextDirect(true), SettingsEvent.OpenComputers), events)
    }

    @Test
    fun appearanceIsPickedInASheetThatCloses() {
        show()
        composeRule.onNodeWithText("Appearance").performScrollTo().performClick()
        composeRule.waitForIdle()
        shot("s-root_appearance_dark")
        composeRule.onNodeWithText("Same as the phone").assertIsSelected()
        composeRule.onNodeWithText("Light").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Dark").assertDoesNotExist()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.SetTheme(ThemeChoice.Light)), events)
    }

    @Test
    fun theDictationRowOpensTheLanguageSheetAndIsGoneWithoutARecognizer() {
        var state by mutableStateOf(ready)
        draw { SettingsScreen(state, everyRow) { events += it } }
        composeRule.onNodeWithText("Dictation").performScrollTo().performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.OpenDictationLanguage), events)
        state = ready.copy(dictationLanguage = null)
        composeRule.onNodeWithText("Dictation").assertDoesNotExist()
    }

    @Test
    fun cardsInRepliesSaysWhenItWasNotSaved() {
        var state by mutableStateOf(ready)
        draw { SettingsScreen(state, everyRow) { events += it } }
        composeRule.onNodeWithText("Cards in replies").performScrollTo().assertIsOn().performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.SetCards(false)), events)
        state = ready.copy(cardsNotSaved = true)
        composeRule.onNodeWithText("The computer did not save this. Try again.").performScrollTo()
        shot("s-root_cards_not_saved_dark")
    }

    @Test
    fun signOutAsksFirst() {
        draw { AccountScreen(ready) { events += it } }
        shot("s-account_dark")
        composeRule.onNodeWithText("Sign out").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Sign out of Troupe?").assertExists()
        shot("s-account_confirm_dark")
        assertEquals(emptyList<SettingsEvent>(), events)

        composeRule.onAllNodesWithText("Sign out").onLast().performClick()

        assertEquals(listOf<SettingsEvent>(SettingsEvent.SignOut), events)
    }

    @Test
    fun theAccountPageLightAndPairedOnly() {
        draw(dark = false) { AccountScreen(ready.copy(signedIn = false, connectLogin = null)) { events += it } }
        composeRule.onNodeWithText("Not signed in").assertExists()
        composeRule.onNodeWithText("Sign out").assertHasClickAction()
        shot("s-account_paired_light")
    }

    @Test
    fun aboutHasTheVersionAndTheConnectionLog() {
        draw { AboutScreen(ready.copy(logCopied = true)) { events += it } }
        composeRule.onNodeWithText("0.7.2").assertExists()
        composeRule.onNodeWithText("1042").assertExists()
        composeRule.onNodeWithText("Copied").assertExists()
        shot("s-about_dark")
        composeRule.onNodeWithText("Copy connection log").performClick()
        composeRule.onNodeWithContentDescription("Back").performClick()
        assertEquals(listOf(SettingsEvent.CopyConnectionLog, SettingsEvent.Back), events)
    }

    @Test
    fun aboutLight() {
        draw(dark = false) { AboutScreen(ready) {} }
        shot("s-about_light")
    }

    @Test
    fun theReportSheetWritesThenSends() {
        show(ready.copy(bugReport = BugReportUi(title = "Chat froze", description = "After a long turn")))
        composeRule.waitForIdle()
        shot("s-report_dark")
        composeRule.onNodeWithText(SettingsCopy.BUG_SEND).performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.SubmitBugReport), events)
    }

    @Test
    fun aLongReportKeepsItsButtonAndWhatIsWrongOnTheScreen() {
        val long = List(80) { "Step ${it + 1}: open the chat and wait" }.joinToString("\n")
        show(ready.copy(bugReport = BugReportUi(description = long, error = SettingsCopy.BUG_TITLE_EMPTY)))
        composeRule.waitForIdle()
        shot("s-report_long_dark")
        composeRule.onNodeWithText("Give the report a short title.").assertIsDisplayed()
        composeRule.onNodeWithText("Send report").assertIsDisplayed().performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.SubmitBugReport), events)
    }

    @Test
    fun aFiledReportOffersTheIssue() {
        show(ready.copy(bugReport = BugReportUi(title = "Chat froze", stage = BugReportStage.Filed("https://github.com/o/r/issues/1"))))
        composeRule.waitForIdle()
        shot("s-report_filed_dark")
        composeRule.onNodeWithText(SettingsCopy.BUG_OPEN_ISSUE).performClick()
        assertEquals(listOf<SettingsEvent>(SettingsEvent.OpenFiledIssue), events)
    }

    @Test
    fun aReportTheComputerCouldNotFileSaysItWasCopied() {
        show(ready.copy(bugReport = BugReportUi(title = "x", stage = BugReportStage.CopiedInstead("gh is not signed in"))))
        composeRule.waitForIdle()
        composeRule.onNodeWithText(SettingsCopy.BUG_COPIED).assertExists()
        shot("s-report_copied_dark")
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun onTheSmallestPhone() = everyPage("320", textScale = 1f)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun atOneAndAHalfTheTextSize() = everyPage("150", textScale = 1.5f)

    private val pages: Map<String, @Composable () -> Unit> = mapOf(
        "settings" to @Composable { SettingsScreen(ready, everyRow) {} },
    )

    /** The top of each page, and its end. */
    private fun everyPage(size: String, textScale: Float) {
        var name by mutableStateOf(pages.keys.first())
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = true, reducedMotion = true) { key(name) { pages.getValue(name)() } }
            }
        }
        pages.keys.forEach { page ->
            name = page
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page.png")
            repeat(4) { composeRule.onRoot().performTouchInput { swipeUp() } }
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page-end.png")
        }
    }
}
