package dev.usetroupe.android.feature.chat.connectors

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.AddPage
import dev.usetroupe.android.feature.chat.composer.AddToChatSheet
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.ChangesRequest
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.MenuFakes
import dev.usetroupe.android.feature.chat.composer.RecentPhotoSource
import dev.usetroupe.android.feature.chat.composer.RecentPhotos
import dev.usetroupe.android.feature.chat.composer.ViewOnlyCard
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Connectors in the Add sheet in each state (`p-conns`, `p-conns2`, `p-restart`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ConnectorsPageTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<AssistEvent>()

    private fun sheet(assist: ComposerAssist, dark: Boolean = true) = composeRule.setContent {
        TroupeTheme(dark = dark, reducedMotion = true) {
            Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                AddToChatSheet(
                    visible = true,
                    enabled = true,
                    assist = assist,
                    attached = emptySet(),
                    onDismiss = {},
                    onPick = {},
                    onAssist = { events += it },
                    recent = RecentPhotoSource(RecentPhotos.Shown(emptyList()), allow = {}, toggle = { _, _ -> }),
                )
            }
        }
    }

    private fun picture(name: String, state: ConnectorsUiState, dark: Boolean = true, of: ComposerAssist = MenuFakes.add) {
        sheet(ConnectorFakes.page(state, of), dark)
        // The logos are drawn off the main thread.
        repeat(3) {
            Thread.sleep(LOGO_WAIT_MS)
            composeRule.waitForIdle()
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/connectors/$name.png")
    }

    private fun says(vararg lines: String) = lines.forEach { composeRule.onNodeWithText(it).assertIsDisplayed() }

    private fun sent() = events.map { (it as AssistEvent.Connectors).event }

    private fun switch(name: String) = composeRule.onNodeWithTag("connector-$name")

    @Test
    fun theRowCountsTheOnesThatAreOnAndOpensThePage() {
        sheet(ConnectorFakes.add)
        says("4 on")
        composeRule.onNodeWithTag("attach-connectors").performClick()
        assertEquals(listOf<AssistEvent>(AssistEvent.OpenPage(AddPage.Connectors)), events)
    }

    @Test
    fun aComputerWithoutConnectorsSaysSoOnTheRow() {
        sheet(MenuFakes.add.copy(connectors = ConnectorFakes.state(emptyList())))
        says("None yet")
    }

    @Test
    fun aComputerThatHasNoConnectorsToTellHasNoRow() {
        sheet(MenuFakes.add)
        composeRule.onAllNodesWithText("Connectors").assertCountEquals(0)
    }

    /** 320dp: beside the button "Unreachable" broke after its eighth letter. */
    @Test
    @Config(qualifiers = "w320dp-h740dp-xxhdpi")
    fun onANarrowPhoneTheButtonStandsUnderTheWords() {
        sheet(ConnectorFakes.page(ConnectorFakes.state(ConnectorFakes.known)))
        val words = composeRule.onNodeWithText("Unreachable", useUnmergedTree = true).getUnclippedBoundsInRoot()
        val button = composeRule.onNodeWithContentDescription("Try Supabase again").getUnclippedBoundsInRoot()
        assertTrue("$button is under $words", button.top >= words.bottom)
        assertTrue("one line: $words", words.height < 30.dp)
    }

    @Test
    fun onAndOff() {
        picture("p-conns", ConnectorFakes.state())
        says("For every chat you start next on Studio.")
        switch("Linear").assertIsOn().assertHeightIsAtLeast(48.dp).performClick()
        switch("Notion").assertIsOff().assert(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Switch)).performClick()
        assertEquals(listOf(ConnectorEvent.Switch("id-linear", false), ConnectorEvent.Switch("id-notion", true)), sent())
    }

    @Test
    fun addStandsUnderTheNames() {
        sheet(ConnectorFakes.page(ConnectorFakes.state()))
        fun left(words: String) = composeRule.onNodeWithText(words, useUnmergedTree = true).getUnclippedBoundsInRoot().left.value
        assertEquals(left("Linear"), left("Add a connector"), 0.5f)
    }

    @Test fun onAndOffLight() = picture("p-conns-light", ConnectorFakes.state(), dark = false)

    @Test
    fun howEachOneDoes() {
        picture("p-conns2", ConnectorFakes.state(ConnectorFakes.known))
        says("Needs sign-in", "Unreachable", "24 tools", "41 tools")
        composeRule.onNodeWithText("Sign in").performClick()
        composeRule.onNodeWithText("Try again").performClick()
        assertEquals(listOf(ConnectorEvent.SignIn("id-sentry"), ConnectorEvent.TryAgain("id-supabase")), sent())
    }

    @Test fun howEachOneDoesLight() = picture("p-conns2-light", ConnectorFakes.state(ConnectorFakes.known), dark = false)

    @Test
    fun checking() {
        picture(
            "checking",
            ConnectorFakes.state(
                listOf(
                    ConnectorFakes.rows[0].copy(status = ConnectorStatusUi.Works(1)),
                    ConnectorFakes.rows[1].copy(status = ConnectorStatusUi.Checking),
                    ConnectorFakes.rows[2].copy(status = ConnectorStatusUi.NeedsSignIn(opening = true)),
                    ConnectorFakes.rows[4],
                ),
            ),
        )
        says("1 tool", "Checking", "Opening…")
    }

    @Test
    fun aConnectorTheAgentCannotUseKeepsItsSwitch() {
        picture(
            "unsupported",
            ConnectorFakes.state(ConnectorFakes.rows.mapIndexed { i, row -> if (i in 1..2) row.copy(unsupportedBy = "Codex") else row }, ChatConnectorsUi.Current),
        )
        composeRule.onAllNodesWithText("Codex cannot use this connector.").assertCountEquals(2)
        says("This chat uses the ones that are on. A change counts for every chat you start next on Studio.")
        switch("GitHub").performClick()
        assertEquals(listOf<ConnectorEvent>(ConnectorEvent.Switch("id-github", false)), sent())
    }

    @Test
    fun aChatWithTheOldListRestarts() {
        picture("p-restart", ConnectorFakes.state(chat = ChatConnectorsUi.Previous()))
        says("This chat keeps the old list until it restarts.")
        composeRule.onNodeWithText("Restart chat").performClick()
        assertEquals(listOf<ConnectorEvent>(ConnectorEvent.RestartChat()), sent())
    }

    @Test fun aChatWithTheOldListRestartsLight() = picture("p-restart-light", ConnectorFakes.state(chat = ChatConnectorsUi.Previous()), dark = false)

    @Test
    fun aRestartThatStopsWorkAsksFirst() {
        sheet(ConnectorFakes.page(ConnectorFakes.state(chat = ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = true)))))
        composeRule.onNodeWithText("Restart chat").performClick()
        assertEquals(emptyList<ConnectorEvent>(), sent())
        says("A restart stops the work this chat still does in the background.")
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/connectors/restart-confirm.png")
        composeRule.onNodeWithTag("connectors-restart-confirm").performClick()
        assertEquals(listOf<ConnectorEvent>(ConnectorEvent.RestartChat(mayStopWork = true)), sent())
    }

    @Test
    fun aRestartThatMetNewWorkAsksUntilTheAnswer() {
        sheet(ConnectorFakes.page(ConnectorFakes.state(chat = ChatConnectorsUi.Previous(RestartUi.Ready(stopsBackgroundWork = true, asks = true)))))
        says("A restart stops the work this chat still does in the background.")
        composeRule.onNodeWithText("Cancel").performClick()
        assertEquals(listOf<ConnectorEvent>(ConnectorEvent.KeepChat), sent())
    }

    @Test
    fun theQuestionDoesNotComeBackForWorkThatStartsLater() {
        var restart by mutableStateOf<RestartUi>(RestartUi.Ready(stopsBackgroundWork = true))
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { RestartFooter(restart) {} } }
        composeRule.onNodeWithTag("connectors-restart").performClick()
        composeRule.onNodeWithTag("connectors-restart-confirm").assertExists()

        restart = RestartUi.Blocked("Wait until this reply finishes.")
        composeRule.waitForIdle()
        restart = RestartUi.Ready(stopsBackgroundWork = true)
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("connectors-restart-confirm").assertDoesNotExist()
        composeRule.onNodeWithTag("connectors-restart").assertExists()
    }

    @Test
    fun aChatThatCannotRestartSaysWhy() {
        picture("restart-blocked", ConnectorFakes.state(chat = ChatConnectorsUi.Previous(RestartUi.Blocked("Wait until this reply finishes."))))
        says("This chat keeps the old list until it restarts. Wait until this reply finishes.")
        composeRule.onAllNodesWithText("Restart chat").assertCountEquals(0)
    }

    @Test
    fun aPhoneThatCanOnlyWatch() {
        picture("view-only", ConnectorFakes.state().copy(viewOnly = ViewOnlyCard("Studio")))
        says("This phone can only watch. Ask on Studio for permission to change this.")
        switch("Linear").assertIsNotEnabled()
        composeRule.onAllNodesWithText("Add a connector").assertCountEquals(0)
        composeRule.onNodeWithText("Ask for access").performClick()
        assertEquals(listOf<ConnectorEvent>(ConnectorEvent.AskForAccess), sent())
    }

    @Test
    fun aPhoneThatAskedShowsItsCode() {
        picture("view-only-asked", ConnectorFakes.state().copy(viewOnly = ViewOnlyCard("Studio", ChangesRequest.Requested("482913"))))
        says("This phone can only watch. Approve it on Studio. Check that it shows the code 482 913.")
    }

    @Test
    fun noneYet() {
        picture("empty", ConnectorFakes.state(emptyList()))
        says("No connectors yet. Add one and every agent on Studio can use it.")
        composeRule.onNodeWithTag("connectors-add").performClick()
        assertEquals(listOf<ConnectorEvent>(ConnectorEvent.Add), sent())
    }

    @Test
    fun theGearOpensThePagesInSettings() {
        sheet(ConnectorFakes.page(ConnectorFakes.state()))
        composeRule.onNodeWithContentDescription("Manage connectors").performClick()
        assertEquals(listOf<ConnectorEvent>(ConnectorEvent.Manage), sent())
    }

    @Test
    fun aListThisAppCannotRead() {
        picture("unreadable", ConnectorsUiState(ConnectorListUi.Unreadable))
        says("This app cannot read the connector list of Studio. Update the app, or change it on Studio.")
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi", fontScale = 2f)
    fun atTwiceTheText() {
        val long = ConnectorFakes.known.take(3).mapIndexed { i, row ->
            if (i == 0) row.copy(name = "Incident reports for the payments team in the back office") else row
        }
        picture("p-conns2-200", ConnectorFakes.state(long, ChatConnectorsUi.Previous()), of = MenuFakes.addLong)
        composeRule.onNodeWithText("Restart chat").assertIsDisplayed()
        switch("Linear").performScrollTo().assertIsDisplayed()
    }

    private companion object {
        const val LOGO_WAIT_MS = 100L
    }
}
