package dev.usetroupe.android.feature.settings

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.height
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.shiftsBetween
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.feature.settings.accounts.AccountsList
import dev.usetroupe.android.feature.settings.accounts.AccountsScreen
import dev.usetroupe.android.feature.settings.accounts.AccountsUiState
import dev.usetroupe.android.feature.settings.accounts.ProviderAccountsUi
import dev.usetroupe.android.feature.settings.accounts.SettingsAccount
import dev.usetroupe.android.feature.settings.accounts.UsageLine
import dev.usetroupe.android.feature.settings.agents.AgentPlace
import dev.usetroupe.android.feature.settings.agents.AgentTask
import dev.usetroupe.android.feature.settings.agents.AgentsList
import dev.usetroupe.android.feature.settings.agents.AgentsScreen
import dev.usetroupe.android.feature.settings.agents.AgentsUiState
import dev.usetroupe.android.feature.settings.agents.SecretActions
import dev.usetroupe.android.feature.settings.agents.SettingsAgent
import dev.usetroupe.android.feature.settings.connectors.ConnectorListUi
import dev.usetroupe.android.feature.settings.connectors.ConnectorsScreen
import dev.usetroupe.android.feature.settings.connectors.ConnectorsUi
import dev.usetroupe.android.feature.settings.connectors.SettingsConnector
import dev.usetroupe.android.feature.settings.skills.SettingsSkill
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

/** Settings ask the computer page by page: what it answers late moves no row a finger may be on its way to. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class SettingsStillTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val none = emptyList<String>()
    private val studio = SettingsComputer("a", "Studio", ComputerStatus.Online, inUse = true)
    private val secrets = SecretActions(open = {}, copy = {})

    private val ready = SettingsUiState(signedIn = true, connectLogin = "octo", hasComputers = true, computer = studio, theme = ThemeChoice.System, dictationLanguage = "English", cards = true, version = "0.7.2", build = "1042")
    private val unread = SettingsLink.entries.associateWith { SettingsRow() }
    private val read = mapOf(
        SettingsLink.Connectors to SettingsRow("4 on"),
        SettingsLink.Agents to SettingsRow("1 needs sign-in", needsYou = true),
        SettingsLink.Accounts to SettingsRow("71% used"),
        SettingsLink.Skills to SettingsRow("18"),
        SettingsLink.Subagents to SettingsRow("Up to 4"),
        SettingsLink.Projects to SettingsRow("4"),
        SettingsLink.Devices to SettingsRow("1 waiting", needsYou = true),
        SettingsLink.Notifications to SettingsRow("Needs you, failed"),
    )

    private fun root(from: SettingsUiState, to: SettingsUiState = ready, fromRows: Map<SettingsLink, SettingsRow> = read, textScale: Float = 1f) =
        composeRule.shiftsBetween(from to fromRows, to to read, textScale) { (state, rows) -> SettingsScreen(state, rows) {} }

    @Test
    fun theValuesArriveInTheirRows() = assertEquals(none, root(ready, fromRows = unread))

    /** The agents mostly have nothing to say, so their row waits for nothing. */
    @Test
    fun theValuesArriveInTheirRowsInLargeText() = assertEquals(none, root(ready, fromRows = unread + (SettingsLink.Agents to read.getValue(SettingsLink.Agents)), textScale = 2f))

    @Test
    fun aRowWithNothingToSayKeepsNoEmptyLineInLargeText() {
        val rows = unread + (SettingsLink.Projects to SettingsRow.Nothing)
        composeRule.setContent {
            TroupeTheme(reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) { SettingsScreen(ready, rows) {} }
            }
        }
        fun height(row: String) = composeRule.onNode(hasText(row) and hasClickAction()).getUnclippedBoundsInRoot().height.value
        assertTrue("Skills ${height("Skills")}, Projects ${height("Projects")}", height("Skills") - height("Projects") > 8f)
        assertEquals("nobody has asked the agents yet", height("Projects"), height("Agents"), 1f)
    }

    @Test
    fun theSwitchForCardsArrivesInItsRow() = assertEquals(none, root(ready.copy(cards = null)))

    @Test
    fun aChoiceThatWasNotSavedSaysSoInPlace() = assertEquals(none, root(ready, ready.copy(cardsNotSaved = true)))

    private val limits = listOf(UsageLine("5-hour limit", "71%, resets 18:40", 0.71f), UsageLine("Weekly limit", "34%, resets Thu", 0.34f))

    private fun accounts(windows: List<UsageLine>, checking: String? = null) = AccountsUiState(
        studio,
        AccountsList.Ready(
            listOf(
                ProviderAccountsUi(
                    AccountProvider.Claude,
                    AgentLogoSpec(templateId = "claude-acp"),
                    listOf(
                        SettingsAccount("default", "Personal", "Max plan, new chats use this", isDefault = true, builtin = true, windows = windows),
                        SettingsAccount("work", "Work", "Pro plan", windows = windows),
                    ),
                    switchesAtLimit = true,
                ),
            ),
        ),
        canAdd = true,
        checking = checking,
    )

    private fun accounts(from: AccountsUiState, to: AccountsUiState) =
        composeRule.shiftsBetween(from, to) { AccountsScreen(it, onBack = {}, onAskForAccess = {}, onOpenUrl = {}, secrets = secrets) {} }

    @Test
    fun aCheckOfAnAccountMovesNoOther() = assertEquals(none, accounts(accounts(limits), accounts(limits, checking = "default")))

    private fun agents(says: Boolean) = AgentsUiState(
        studio,
        AgentsList.Ready(
            listOf(
                SettingsAgent("claude", "Claude Code", AgentLogoSpec(templateId = "claude-acp"), says = "Signed in, 2 accounts".takeIf { says }, hasAccounts = true),
                SettingsAgent("gemini", "Gemini CLI", AgentLogoSpec(templateId = "gemini"), says = "Signed out".takeIf { says }, warns = says, task = AgentTask.SignIn.takeIf { says }),
                SettingsAgent("cursor", "Cursor", AgentLogoSpec(templateId = "cursor"), AgentPlace.NotInstalled, task = AgentTask.Install),
            ),
        ),
    )

    @Test
    fun whatAnAgentSaysArrivesInItsRow() = assertEquals(
        none,
        composeRule.shiftsBetween(agents(says = false), agents(says = true)) { AgentsScreen(it, onBack = {}, onOpenAccounts = {}, onAskForAccess = {}, secrets = secrets) {} },
    )

    private val connectors = listOf("Linear", "GitHub", "Sentry", "Supabase").map { SettingsConnector("id-$it", it, "mcp.$it.com".lowercase(), on = true) }

    @Test
    fun theStateOfAConnectorArrivesInItsRow() = assertEquals(
        none,
        composeRule.shiftsBetween(connectors, connectors.map { it.copy(status = if (it.name == "GitHub") ConnectorStatus.SignInNeeded else if (it.name == "Sentry") ConnectorStatus.Unreachable else null) }) {
            ConnectorsScreen(ConnectorsUi(studio, ConnectorListUi.Ready(it)), onBack = {}, onOpen = {}, onAdd = {}, onAskForAccess = {}) {}
        },
    )

    @Test
    fun theSkillsArriveUnderTheSearch() = assertEquals(
        none,
        composeRule.shiftsBetween(SkillsUiState(studio), SkillsUiState(studio, list = SkillsList.Ready("troupe-web", emptyList(), List(20) { SettingsSkill("skill-$it", "What it does.", "/s/$it/SKILL.md") }))) {
            SkillsScreen(it, onBack = {}) {}
        },
    )
}
