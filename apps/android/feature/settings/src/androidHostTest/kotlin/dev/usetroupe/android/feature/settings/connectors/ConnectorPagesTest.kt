package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorTool
import dev.usetroupe.android.core.data.connectors.InstallFact
import dev.usetroupe.android.core.data.connectors.InstallValues
import dev.usetroupe.android.core.data.connectors.InstallWarning
import dev.usetroupe.android.core.data.connectors.facts
import dev.usetroupe.android.core.data.connectors.linkTo
import dev.usetroupe.android.core.data.connectors.review
import dev.usetroupe.android.core.data.connectors.warningWords
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.InstallField
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.WatchOnly
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The connector pages of Settings as the mockup has them (`s-conns`, `s-conn`, `s-catalog`, `s-review`, `s-addlink`, `s-none`, `s-watch`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ConnectorPagesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val studio = SettingsComputer("a", "Studio", ComputerStatus.Online, inUse = true)
    private val watched = studio.copy(watch = WatchOnly(ask = SettingsCopy.WATCH_ASK))

    private val agents = WorksWith(
        listOf("claude-acp" to "Claude Code", "codex-acp" to "Codex", "gemini" to "Gemini").map { (id, name) -> ConnectorAgent(name, AgentLogoSpec(id, null, null)) },
        not = listOf("OpenCode"),
    )
    private val linear = SettingsConnector("id-linear", "Linear", "mcp.linear.app", on = true, logo = ConnectorLogos.linear, works = agents)
    private val sentry = SettingsConnector("id-sentry", "Sentry", "mcp.sentry.dev", on = true, logo = ConnectorLogos.sentry, works = agents)
    private val files = SettingsConnector(
        "id-files",
        "Design files",
        "npx design-files-mcp",
        on = false,
        works = agents.copy(not = emptyList(), everyone = true),
        command = listOf("npx", "-y", "design-files-mcp"),
    )
    private val rows = listOf(
        linear,
        SettingsConnector("id-github", "GitHub", "api.githubcopilot.com", on = true, logo = ConnectorLogos.github),
        sentry,
        SettingsConnector("id-supabase", "Supabase", "mcp.supabase.com", on = true, logo = ConnectorLogos.supabase),
        SettingsConnector("id-notion", "Notion", "mcp.notion.com", on = false, logo = ConnectorLogos.notion),
        files,
    )
    private val broken = rows.map {
        when (it) {
            sentry -> it.copy(status = ConnectorStatus.SignInNeeded)
            rows[3] -> it.copy(status = ConnectorStatus.Unreachable)
            else -> it
        }
    }

    private val events = mutableListOf<ConnectorsEvent>()
    private val formEvents = mutableListOf<FormEvent>()
    private val catalogEvents = mutableListOf<CatalogEvent>()
    private val went = mutableListOf<String>()

    private fun draw(dark: Boolean = true, textScale: Float = 1f, content: @Composable () -> Unit) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = dark, reducedMotion = true, content = content)
            }
        }
        composeRule.waitForIdle()
    }

    private fun shot(name: String) {
        // The logos are drawn off the main thread.
        repeat(3) {
            Thread.sleep(LOGO_WAIT_MS)
            composeRule.waitForIdle()
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/connectors/$name.png")
    }

    private fun says(vararg lines: String) = lines.forEach { composeRule.onNodeWithText(it).assertIsDisplayed() }

    private fun ui(list: List<SettingsConnector> = rows, computer: SettingsComputer = studio) = ConnectorsUi(computer, ConnectorListUi.Ready(list))

    private fun list(state: ConnectorsUi = ui(), dark: Boolean = true, textScale: Float = 1f) = draw(dark, textScale) {
        ConnectorsScreen(state, onBack = {}, onOpen = { went += "open $it" }, onAdd = { went += "add" }, onAskForAccess = { went += "ask" }) { events += it }
    }

    private fun one(connector: SettingsConnector, computer: SettingsComputer = studio, dark: Boolean = true, textScale: Float = 1f, tooOld: Boolean = false, pasted: String? = null) =
        draw(dark, textScale) {
            ConnectorScreen(
                ui(computer = computer).copy(saysNothing = tooOld),
                connector,
                onBack = {},
                onEdit = { went += "edit" },
                onAskForAccess = { went += "ask" },
                onPaste = { pasted },
            ) { events += it }
        }

    private fun catalog(list: CatalogListUi, query: String = "", install: InstallUi? = null, computer: SettingsComputer = studio, dark: Boolean = true, textScale: Float = 1f) =
        draw(dark, textScale) {
            CatalogScreen(CatalogUi(computer, query, list, install), onBack = {}, onAddLink = { went += "link" }, onAskForAccess = {}) { catalogEvents += it }
        }

    @Test
    fun aRowOpensItsPageAndItsSwitchDoesNot() {
        list()
        says("Every agent here can use these. A change counts for the next chat you start.", useSubstring = true)
        composeRule.onNodeWithContentDescription("Use Linear").assertIsOn().performClick()
        composeRule.onNodeWithContentDescription("Use Notion").assertIsOff().performClick()
        assertEquals(listOf<ConnectorsEvent>(ConnectorsEvent.Switch("id-linear", false), ConnectorsEvent.Switch("id-notion", true)), events)
        composeRule.onNodeWithText("api.githubcopilot.com").performClick()
        composeRule.onNodeWithText("Add a connector").performClick()
        composeRule.onNodeWithContentDescription("Add a connector").performClick()
        assertEquals(listOf("open id-github", "add", "add"), went)
        shot("s-conns_dark")
    }

    private fun says(line: String, useSubstring: Boolean) = composeRule.onNodeWithText(line, substring = useSubstring).assertIsDisplayed()

    @Test
    fun theListLight() {
        list(dark = false)
        shot("s-conns_light")
    }

    @Test
    fun aBrokenOneSaysItInWordsAndHasItsRepair() {
        list(ui(broken))
        says("Needs sign-in", "Unreachable")
        composeRule.onNodeWithContentDescription("Sign in to Sentry").performClick()
        composeRule.onNodeWithContentDescription("Try Supabase again").performClick()
        assertEquals(listOf<ConnectorsEvent>(ConnectorsEvent.SignIn("id-sentry"), ConnectorsEvent.TryAgain("id-supabase")), events)
        shot("s-conns_broken_dark")
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun onANarrowPhoneTheRepairIsOnThePageAndTheRowSaysWhatIsWrong() {
        list(ui(broken))
        composeRule.onNodeWithContentDescription("Try Supabase again").assertDoesNotExist()
        says("Needs sign-in", "Unreachable")
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun anAddressGoesOnBehindADotAtALargeTextSize() {
        list(textScale = 1.5f)
        val found = mutableListOf<TextLayoutResult>()
        val node = composeRule.onNodeWithText("githubcopilot", substring = true, useUnmergedTree = true).fetchSemanticsNode()
        composeRule.runOnIdle { node.config[SemanticsActions.GetTextLayoutResult].action!!(found) }
        val drawn = found.single()
        val lines = List(drawn.lineCount) { drawn.layoutInput.text.text.substring(drawn.getLineStart(it), drawn.getLineEnd(it)).filterNot { c -> c == '\u200B' } }
        assertEquals(listOf("api.githubcopilot.", "com"), lines)
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun theListAtTwiceTheTextOnASmallPhone() {
        list(ui(broken), textScale = 2f)
        composeRule.onNodeWithContentDescription("Sign in to Sentry").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Use Linear").assertIsDisplayed()
        shot("s-conns_200_dark")
    }

    @Test
    fun noneYetHasOneSentenceAndOneButton() {
        list(ui(emptyList()))
        says("No connectors yet", "Connect Linear, GitHub or your own server. Every agent on Studio can use it.")
        composeRule.onNodeWithText("Add a connector").performClick()
        assertEquals(listOf("add"), went)
        shot("s-none_dark")
    }

    @Test
    fun aPhoneThatCanOnlyWatchSeesTheListAndAsks() {
        list(ui(computer = watched))
        says("This phone can only watch.")
        composeRule.onNodeWithContentDescription("Use Linear").assertIsNotEnabled()
        composeRule.onAllNodesWithText("Add a connector").assertCountEquals(0)
        composeRule.onNodeWithContentDescription("Add a connector").assertDoesNotExist()
        composeRule.onNodeWithText("Ask for access").performClick()
        assertEquals(listOf("ask"), went)
        shot("s-watch_dark")
    }

    @Test
    fun aComputerThatIsAwayKeepsTheListAndChangesNothing() {
        list(ui(computer = studio.copy(status = ComputerStatus.Offline)))
        composeRule.onNodeWithContentDescription("Use Linear").assertIsNotEnabled()
        composeRule.onNodeWithContentDescription("Add a connector").assertIsNotEnabled()
        shot("s-conns_offline_dark")
    }

    @Test
    fun oneConnector() {
        one(linear)
        says("Not supported by OpenCode", "From the next chat on")
        composeRule.onNodeWithText("Address and keys").performClick()
        composeRule.onNodeWithText("Remove").performClick()
        assertEquals(listOf("edit"), went)
        assertEquals(listOf<ConnectorsEvent>(ConnectorsEvent.Remove("id-linear")), events)
        shot("s-conn_dark")
    }

    @Test
    fun beforeAnAgentHasStartedItSaysWhenItsAgentsAreKnown() {
        one(linear.copy(works = WorksWith.Unknown))
        says("Works with", "Known once an agent has started")
    }

    @Test
    fun itsToolsShowWhenTheyAreKnown() {
        val tools = List(12) { ConnectorTool("linear_tool_$it", "Does $it") }
        one(linear.copy(status = ConnectorStatus.Works(tools)), dark = false)
        shot("s-conn_tools_light")
        composeRule.onNodeWithText("linear_tool_8").assertDoesNotExist()
        composeRule.onNodeWithText("4 more").performScrollTo().performClick()
        composeRule.onNodeWithText("linear_tool_11").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun oneThatWantsASignIn() {
        one(sentry.copy(status = ConnectorStatus.SignInNeeded))
        says("Sentry wants you to sign in.")
        composeRule.onNodeWithContentDescription("Sign in to Sentry").performClick()
        assertEquals(listOf<ConnectorsEvent>(ConnectorsEvent.SignIn("id-sentry")), events)
        composeRule.onNodeWithText("Paste").assertDoesNotExist()
        shot("s-conn2_dark")
    }

    @Test
    fun aSignInInTheBrowserCanEndWithItsAddress() {
        one(sentry.copy(status = ConnectorStatus.SignInNeeded, signIn = SignInStep.InBrowser), pasted = "http://127.0.0.1:1/cb?code=c-1")
        says("Page did not come back? Copy its address and paste it here.", "Finish the sign-in in the browser.")
        composeRule.onNodeWithTag("connector-paste").performClick()
        assertEquals("http://127.0.0.1:1/cb?code=c-1", (events.single() as ConnectorsEvent.PasteAddress).text)
        assertFalse("c-1" in events.single().toString())
        shot("s-signin_dark")
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun aSignInAtTwiceTheTextOnASmallPhone() {
        one(sentry.copy(status = ConnectorStatus.SignInNeeded, signIn = SignInStep.InBrowser), textScale = 2f)
        composeRule.onNodeWithTag("connector-paste").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Sign in to Sentry").assertIsDisplayed()
        shot("s-signin_200_dark")
    }

    @Test
    fun aSignInThatIsBeingFinishedCannotBeStartedOver() {
        one(sentry.copy(status = ConnectorStatus.SignInNeeded, signIn = SignInStep.Finishing))
        says("The browser is done.", "Finishing…")
        composeRule.onNodeWithContentDescription("Sign in to Sentry").assertIsNotEnabled()
        composeRule.onNodeWithText("Paste").assertDoesNotExist()
    }

    @Test
    fun aConnectorNobodyCanReadYetHasAWayBack() {
        draw {
            ConnectorUnknownScreen(ConnectorsUi(SettingsComputer("host-a", "Studio", ComputerStatus.Offline), ConnectorListUi.Loading), onBack = { went += "back" })
        }
        says("The connectors show when Studio is back.")
        composeRule.onNodeWithContentDescription("Back").performClick()
        assertEquals(listOf("back"), went)
    }

    @Test
    fun aVeryLongLinePutsTheWarningFirst() {
        fun review(value: String) = ReviewUi("Add Notes?", listOf(InstallFact("Runs on Studio", value, code = true)), listOf(InstallWarning("This runs a program on Studio with your permissions.")))
        assertFalse(review("npx\n-y\nnotes-mcp").warnFirst)
        assertTrue(review("npx\n" + "x".repeat(2_000)).warnFirst)
    }

    @Test
    fun aCommandIsReadAndOnlyTurnedOffOrRemoved() {
        one(files)
        says("npx\n-y\ndesign-files-mcp", "A command can be changed only on Studio.", "Every agent")
        composeRule.onNodeWithText("Address and keys").assertDoesNotExist()
        composeRule.onNodeWithText("Remove").assertIsDisplayed()
        shot("s-conn_command_dark")
    }

    @Test
    fun aPhoneThatCanOnlyWatchNeitherChangesNorRemovesOne() {
        one(linear, computer = watched)
        composeRule.onNodeWithText("Address and keys").assertDoesNotExist()
        composeRule.onNodeWithText("Remove").assertDoesNotExist()
        shot("s-conn_watch_dark")
    }

    @Test
    fun anOlderComputerIsSaidToTellNothing() {
        one(linear, tooOld = true)
        composeRule.onNodeWithText("Troupe on Studio is too old to check this connector. Update it there. If this one needs a sign-in, do it on Studio.").assertIsDisplayed()
        shot("s-conn_old_dark")
    }

    private val popular = listOf(
        CatalogRow("app.linear/linear", "Linear", "Issues, projects and comments", ConnectorLogos.linear, added = true),
        CatalogRow("io.github.getsentry/sentry-mcp", "Sentry", "Errors, traces and releases", ConnectorLogos.sentry),
        CatalogRow("com.supabase/mcp", "Supabase", "Tables, functions and logs", ConnectorLogos.supabase),
    )
    private val all = listOf(
        CatalogRow("io.example/postgres", "PostgreSQL", "Query a database, read only", cannot = "Install Docker on Studio first."),
        CatalogRow("io.example/weather", "Weather", "A connector with a description that is as long as the registry lets it be, about one hundred signs."),
        CatalogRow("io.example/source", "Source", "Only its code", cannot = "The catalog has only its source code."),
    )

    @Test
    fun theCatalogAddsWhatItCanAndSaysWhyNot() {
        catalog(CatalogListUi.Ready(popular, all, more = false))
        says("Popular", "Added", "All")
        composeRule.onNodeWithText("Install Docker on Studio first.", substring = true).assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Add PostgreSQL").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Add Linear").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Add Sentry").performClick()
        composeRule.onNodeWithText("Add with a link").performClick()
        composeRule.onNodeWithContentDescription("Search the catalog").performTextInput("web")
        assertEquals(listOf(CatalogEvent.Add("io.github.getsentry/sentry-mcp"), CatalogEvent.Search("web")), catalogEvents)
        assertEquals(listOf("link"), went)
        shot("s-catalog_dark")
    }

    /** [spoken] stands for a list on its way, and [waits] says for whom once it takes long. */
    private fun assertComing(spoken: String, waits: String) {
        composeRule.onNodeWithContentDescription(spoken).assertIsDisplayed()
        composeRule.onNodeWithText(waits).assertDoesNotExist()
        composeRule.mainClock.advanceTimeBy(5_000)
        composeRule.onNodeWithContentDescription(spoken).assertIsDisplayed()
        says(waits)
    }

    private fun assertNotComing(spoken: String, waits: String) {
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription(spoken).assertDoesNotExist()
        composeRule.onNodeWithText(waits).assertDoesNotExist()
    }

    @Test
    fun aCatalogOnItsWayShowsThatItComes() {
        var list by mutableStateOf<CatalogListUi>(CatalogListUi.Loading)
        draw { CatalogScreen(CatalogUi(studio, "web", list), onBack = {}, onAddLink = {}, onAskForAccess = {}) {} }
        val words = "Loading the catalog" to "Waiting for Studio to send its catalog."
        assertComing(words.first, words.second)
        shot("catalog-waits")
        list = CatalogListUi.Failed("Couldn't read the catalog.")
        assertNotComing(words.first, words.second)
        says("Couldn't read the catalog.", "Try again")
        list = CatalogListUi.Ready(emptyList(), all, more = false)
        assertNotComing(words.first, words.second)
        says("PostgreSQL")
    }

    @Test
    fun aListOnItsWayShowsThatItComes() {
        var list by mutableStateOf<ConnectorListUi>(ConnectorListUi.Loading)
        draw { ConnectorsScreen(ConnectorsUi(studio, list), onBack = {}, onOpen = {}, onAdd = {}, onAskForAccess = {}) {} }
        val words = "Loading connectors" to "Waiting for Studio to send its connectors."
        assertComing(words.first, words.second)
        list = ConnectorListUi.Unreadable
        assertNotComing(words.first, words.second)
        list = ConnectorListUi.Ready(rows)
        assertNotComing(words.first, words.second)
        says("Linear")
    }

    @Test
    fun theCatalogLight() {
        catalog(CatalogListUi.Ready(popular, all, more = false), dark = false)
        shot("s-catalog_light")
    }

    @Test
    fun theEndOfAPageAsksForTheNextOne() {
        catalog(CatalogListUi.Ready(emptyList(), all, more = true))
        assertEquals(listOf<CatalogEvent>(CatalogEvent.More), catalogEvents)
    }

    @Test
    fun aSearchWithoutAnswerPointsToTheLink() {
        catalog(CatalogListUi.Ready(emptyList(), emptyList(), more = false), query = "zzz")
        says("Nothing in the catalog matches \"zzz\". You can add it with a link.")
    }

    private val postgres = ReviewUi(
        title = "Add PostgreSQL?",
        facts = listOf(
            InstallFact("Runs on Studio", "npx postgres-mcp --read-only", code = true),
            InstallFact("Who can use it", "Every agent on Studio, from the next chat on"),
            InstallFact("Its publisher says", "Query a database, read only"),
        ),
        warnings = listOf(InstallWarning("This runs a program on Studio with your permissions.")),
    )

    @Test
    fun nothingIsSavedBeforeItsReview() {
        catalog(CatalogListUi.Ready(popular, all, more = false), install = InstallUi.Review("PostgreSQL", postgres, hasFields = false))
        says("npx postgres-mcp --read-only", "Every agent on Studio, from the next chat on", "Query a database, read only", "This runs a program on Studio with your permissions.")
        shot("s-review_dark")
        composeRule.onNodeWithTag("connector-approve").performClick()
        composeRule.onNodeWithText("Cancel").performClick()
        assertEquals(listOf(CatalogEvent.Approve, CatalogEvent.Close), catalogEvents)
    }

    @Test
    fun theReviewLight() {
        catalog(CatalogListUi.Ready(popular, all, more = false), install = InstallUi.Review("PostgreSQL", postgres, hasFields = false), dark = false)
        shot("s-review_light")
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun aReviewAtTwiceTheTextKeepsItsButtons() {
        catalog(CatalogListUi.Ready(popular, all, more = false), install = InstallUi.Review("PostgreSQL", postgres, hasFields = false), textScale = 2f)
        composeRule.onNodeWithTag("connector-approve").assertIsDisplayed()
        composeRule.onNodeWithText("Cancel").assertIsDisplayed()
        shot("s-review_200_dark")
    }

    @Test
    fun whatItNeedsIsFilledInFirst() {
        val fields = listOf(
            InstallField("env:KEY", "API key", isRequired = true, isSecret = true, description = "From your account page."),
            InstallField("env:REGION", "Region", choices = listOf("eu", "us"), initial = "eu"),
            InstallField("env:DEBUG", "Write a log", format = "boolean"),
        )
        val values = InstallValues.of(fields).with("env:KEY", "sk-1")
        catalog(CatalogListUi.Loading, install = InstallUi.Fields("Weather", fields, values, missing = setOf("env:REGION")))
        isMasked("API key", 4)
        composeRule.onNodeWithText("Saved as plain text on Studio, and every paired device can read it.", substring = true).assertExists()
        composeRule.onNodeWithText("Review").performClick()
        assertEquals(listOf<CatalogEvent>(CatalogEvent.Review), catalogEvents)
        shot("s-install-fields_dark")
    }

    private fun link(form: ConnectorForm, computer: SettingsComputer = studio, dark: Boolean = true, textScale: Float = 1f) =
        draw(dark, textScale) { AddLinkScreen(computer, form, onBack = {}, onAskForAccess = {}) { formEvents += it } }

    @Test
    fun aLinkIsHonestAboutItsKey() {
        link(ConnectorForm(address = "https://mcp.example.com/mcp", nameHint = "Example"))
        says(
            "Studio connects to it, not this phone.",
            "Example",
            "Saved as plain text on Studio, and every paired device can read it.",
            "Is it a command and not a link? Ask an agent to add it, then approve it here.",
        )
        composeRule.onNodeWithText("Review").performClick()
        assertEquals(listOf<FormEvent>(FormEvent.Submit), formEvents)
        shot("s-addlink_dark")
    }

    @Test
    fun aKeyIsNeverShownAndAVariableIsNotPromised() {
        val form = ConnectorForm(address = "https://mcp.example.com/mcp", name = "Example", key = "\$LINEAR_KEY", keyIsVariable = true)
        link(form, dark = false)
        isMasked("Key, if it needs one", 11)
        says("Studio sends this exactly as typed. It does not look up a variable here.")
        assertFalse("LINEAR_KEY" in form.toString())
        shot("s-addlink_variable_light")
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun aLinkAtTwiceTheTextKeepsItsButton() {
        link(ConnectorForm(address = "nope", addressProblem = "That is not a web address. It looks like https://mcp.example.com."), textScale = 2f)
        composeRule.onNodeWithText("Review").assertIsDisplayed()
        shot("s-addlink_200_dark")
    }

    @Test
    fun aLinkIsReviewedLikeEverythingElse() {
        val review = linkTo("https://mcp.example.com/mcp", "Bearer sk-1").review()
        link(ConnectorForm(name = "Example", review = ReviewUi("Add Example?", review.facts("Studio"), review.warningWords("Studio"))))
        says("https://mcp.example.com/mcp", "Authorization: secret, not shown", "This sends data from your chats to another server.")
        composeRule.onNodeWithTag("connector-approve").performClick()
        assertEquals(listOf<FormEvent>(FormEvent.Approve), formEvents)
        shot("s-addlink_review_dark")
    }

    @Test
    fun aSavedKeyStaysGoesOrIsReplaced() {
        draw {
            EditConnectorScreen(
                studio,
                ConnectorForm("id-linear", "Linear", "https://mcp.linear.app/mcp", keySaved = true, otherHeaders = listOf("X-Team")),
                onBack = {},
                onAskForAccess = {},
            ) { formEvents += it }
        }
        says("Saved. Type to replace it.", "It also sends X-Team. Change that on Studio.")
        composeRule.onNodeWithText("Remove the key").performClick()
        assertEquals(listOf<FormEvent>(FormEvent.DropKey(true)), formEvents)
        shot("s-connedit_dark")
    }

    @Test
    fun nextOnTheKeyboardGoesBehindTheSavedAddress() {
        draw {
            EditConnectorScreen(studio, ConnectorForm("id-linear", "Linear", "https://mcp.linear.app/mcp"), onBack = {}, onAskForAccess = {}) { formEvents += it }
        }
        composeRule.onNodeWithContentDescription("Name").performClick().performImeAction()
        composeRule.onNodeWithContentDescription("Address").assertIsFocused().performTextInput("/v2")
        assertEquals("https://mcp.linear.app/mcp/v2", (formEvents.single() as FormEvent.Address).text)
    }

    private fun drawnAddress(): String =
        composeRule.onNodeWithContentDescription("Address").fetchSemanticsNode().config[SemanticsProperties.EditableText].text

    @Test
    fun aKeyInASavedAddressIsUnderDotsUntilItIsTapped() {
        link(ConnectorForm(address = "https://mcp.example.com/mcp?key=abc"))
        assertEquals("https://mcp.example.com/mcp?•••••••", drawnAddress())
        composeRule.onNodeWithContentDescription("Address").performClick()
        composeRule.waitForIdle()
        assertEquals("https://mcp.example.com/mcp?key=abc", drawnAddress())
    }

    @Test
    fun aKeyInAReviewedAddressIsUnderDotsUntilItIsTapped() {
        val facts = listOf(
            InstallFact("Connects to", "https://mcp.example.com/mcp?key=abc", code = true),
            InstallFact("Reads", "HTTPS://docs.example.com/?key=def", code = true),
        )
        link(ConnectorForm(review = ReviewUi("Add Example?", facts, emptyList())))
        composeRule.onNodeWithText("https://mcp.example.com/mcp?key=abc").assertDoesNotExist()
        composeRule.onNodeWithText("HTTPS://docs.example.com/?•••••••").assertIsDisplayed()
        composeRule.onNodeWithText("https://mcp.example.com/mcp?•••••••").performClick()
        composeRule.onNodeWithText("https://mcp.example.com/mcp?key=abc").assertIsDisplayed()
    }

    /** What the field draws and what TalkBack gets of it. */
    private fun isMasked(field: String, length: Int) {
        val said = composeRule.onNodeWithContentDescription(field).fetchSemanticsNode().config
        assertEquals("•".repeat(length), said[SemanticsProperties.EditableText].text)
        assertTrue(SemanticsProperties.Password in said)
    }

    private companion object {
        const val LOGO_WAIT_MS = 60L
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun onTheSmallestPhone() = everyPage("320", textScale = 1f)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun atOneAndAHalfTheTextSize() = everyPage("150", textScale = 1.5f)

    private val pages: Map<String, @Composable () -> Unit> = mapOf(
        "connectors" to @Composable { ConnectorsScreen(ui(broken), onBack = {}, onOpen = {}, onAdd = {}, onAskForAccess = {}) {} },
        "connector" to @Composable { ConnectorScreen(ui(broken), broken[2], onBack = {}, onEdit = {}, onAskForAccess = {}, onPaste = { null }) {} },
        "catalog" to @Composable { CatalogScreen(CatalogUi(studio, "", CatalogListUi.Ready(popular, all, more = false), null), onBack = {}, onAddLink = {}, onAskForAccess = {}) {} },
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
            // The logos are drawn off the main thread.
            Thread.sleep(LOGO_WAIT_MS)
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page.png")
            repeat(4) { composeRule.onRoot().performTouchInput { swipeUp() } }
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page-end.png")
        }
    }
}
