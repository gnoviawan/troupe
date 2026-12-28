package dev.usetroupe.android.feature.settings

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.feature.settings.accounts.AccountQuestion
import dev.usetroupe.android.feature.settings.accounts.AccountSheet
import dev.usetroupe.android.feature.settings.accounts.AccountsEvent
import dev.usetroupe.android.feature.settings.accounts.AccountsList
import dev.usetroupe.android.feature.settings.accounts.AccountsScreen
import dev.usetroupe.android.feature.settings.accounts.AccountsUiState
import dev.usetroupe.android.feature.settings.accounts.ProviderAccountsUi
import dev.usetroupe.android.feature.settings.accounts.SettingsAccount
import dev.usetroupe.android.feature.settings.accounts.UsageLine
import dev.usetroupe.android.feature.settings.agents.AgentPlace
import dev.usetroupe.android.feature.settings.agents.AgentTask
import dev.usetroupe.android.feature.settings.agents.AgentsEvent
import dev.usetroupe.android.feature.settings.agents.AgentsList
import dev.usetroupe.android.feature.settings.agents.AgentsScreen
import dev.usetroupe.android.feature.settings.agents.AgentsUiState
import dev.usetroupe.android.feature.settings.agents.SecretActions
import dev.usetroupe.android.feature.settings.agents.SettingsAgent
import dev.usetroupe.android.feature.settings.agents.SignInEvent
import dev.usetroupe.android.feature.settings.agents.SignInStep
import dev.usetroupe.android.feature.settings.agents.SignInUi
import dev.usetroupe.android.feature.settings.agents.SignInWay
import dev.usetroupe.android.feature.settings.subagents.SubagentKind
import dev.usetroupe.android.feature.settings.subagents.SubagentRules
import dev.usetroupe.android.feature.settings.subagents.SubagentsEvent
import dev.usetroupe.android.feature.settings.subagents.SubagentsPage
import dev.usetroupe.android.feature.settings.subagents.SubagentsScreen
import dev.usetroupe.android.feature.settings.subagents.SubagentsUiState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

private const val NARROW = "w360dp-h800dp-xxhdpi"

/** Agents, Accounts and usage, and Subagents: what a person sees in each state, and what a tap asks for. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class AgentPagesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val studio = SettingsComputer("a", "Studio", ComputerStatus.Online, inUse = true)
    private val watched = studio.copy(watch = WatchOnly(ask = SettingsCopy.WATCH_ASK))

    private fun logo(id: String) = AgentLogoSpec(templateId = id)

    private val agents = AgentsList.Ready(
        listOf(
            SettingsAgent("claude", "Claude Code", logo("claude-acp"), says = "Signed in, 2 accounts", hasAccounts = true),
            SettingsAgent("codex", "Codex", logo("codex-acp"), says = "Signed in", hasAccounts = true),
            SettingsAgent("gemini", "Gemini CLI", logo("gemini"), says = "Signed out", warns = true, task = AgentTask.SignIn, about = "Google's agent for the command line.", version = "0.9.1"),
            SettingsAgent("opencode", "OpenCode", logo("opencode"), AgentPlace.NotInstalled, task = AgentTask.Install),
            SettingsAgent("cursor", "Cursor", logo("cursor"), AgentPlace.NotInstalled, task = AgentTask.Install),
            SettingsAgent("copilot", "Copilot", logo("github-copilot-cli"), AgentPlace.NotInstalled, task = AgentTask.Install),
            SettingsAgent("devin", "Devin", logo("devin"), AgentPlace.NotInstalled, task = AgentTask.Install),
        ),
    )

    private val mixed = AgentsList.Ready(
        listOf(
            SettingsAgent("claude", "Claude Code", logo("claude-acp"), says = "Sign in again", warns = true, task = AgentTask.SignIn, hasAccounts = true),
            SettingsAgent("goose", "goose", logo("goose"), AgentPlace.Available, says = "Ready", mayNeedSignIn = true, about = "An open agent that runs on this computer.", version = "1.31.0"),
            SettingsAgent("opencode", "OpenCode", logo("opencode"), AgentPlace.NotInstalled, says = "Installing…"),
            SettingsAgent("cursor", "Cursor", logo("cursor"), AgentPlace.NotInstalled, says = "The download failed.", warns = true, task = AgentTask.Install),
            SettingsAgent("node", "An agent with a name that is longer than its row", null, AgentPlace.NotInstalled, says = "Needs Node.js on the computer"),
            SettingsAgent("none", "Junie", logo("junie"), AgentPlace.NotInstalled, says = "Does not run on this computer"),
        ),
    )

    private val work = SettingsAccount(
        "work", "Work", "Pro plan",
        windows = listOf(UsageLine("5-hour limit", "93%, resets 16:05", 0.93f, warns = true), UsageLine("Weekly limit", "58%, resets Mon", 0.58f)),
    )
    private val accounts = AccountsList.Ready(
        listOf(
            ProviderAccountsUi(
                AccountProvider.Claude,
                logo("claude-acp"),
                listOf(
                    SettingsAccount(
                        "default", "Personal", "Max plan, new chats use this", isDefault = true, builtin = true,
                        windows = listOf(UsageLine("5-hour limit", "71%, resets 18:40", 0.71f), UsageLine("Weekly limit", "34%, resets Thu", 0.34f)),
                    ),
                    work,
                ),
                switchesAtLimit = true,
            ),
            ProviderAccountsUi(
                AccountProvider.Codex,
                logo("codex-acp"),
                listOf(SettingsAccount("default", "Personal", "Plus plan, new chats use this", isDefault = true, windows = listOf(UsageLine("5-hour limit", "12%, resets 17:20", 0.12f)))),
            ),
        ),
    )

    private val rules = SubagentRules(
        on = true,
        atOnce = 4,
        levels = 2,
        profiles = listOf(SubagentKind("claude", "Claude Code", "Asks first"), SubagentKind("reviewer", "reviewer", "Codex, small, does not ask")),
    )

    private val agentEvents = mutableListOf<AgentsEvent>()
    private val accountEvents = mutableListOf<AccountsEvent>()
    private val subagentEvents = mutableListOf<SubagentsEvent>()
    private val opened = mutableListOf<String>()
    private val copied = mutableListOf<String>()
    private val secrets = SecretActions(open = { opened += it }, copy = { copied += it })

    private fun draw(dark: Boolean, textScale: Float, content: @Composable () -> Unit) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = dark, reducedMotion = true, content = content)
            }
        }
        composeRule.waitForIdle()
    }

    private fun agentsPage(state: AgentsUiState = AgentsUiState(studio, agents), dark: Boolean = true, textScale: Float = 1f) =
        draw(dark, textScale) {
            AgentsScreen(state, onBack = {}, onOpenAccounts = { opened += "accounts" }, onAskForAccess = { opened += "ask" }, secrets = secrets) { agentEvents += it }
        }

    private fun signIn(step: SignInStep, account: String? = "Work", dark: Boolean = true) =
        agentsPage(AgentsUiState(studio, agents, signIn = SignInUi("Codex", "Studio", account, step)), dark)

    private fun accountsPage(state: AccountsUiState = AccountsUiState(studio, accounts, canAdd = true), dark: Boolean = true, textScale: Float = 1f) =
        draw(dark, textScale) {
            AccountsScreen(state, onBack = {}, onAskForAccess = { opened += "ask" }, onOpenUrl = { opened += it }, secrets = secrets) { accountEvents += it }
        }

    private fun subagentsPage(state: SubagentsUiState = SubagentsUiState(studio, SubagentsPage.Ready(rules)), dark: Boolean = true, textScale: Float = 1f) =
        draw(dark, textScale) { SubagentsScreen(state, onBack = {}, onAskForAccess = { opened += "ask" }) { subagentEvents += it } }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    private fun tap(text: String) = composeRule.onNodeWithText(text).performClick()

    @Test
    fun agents() {
        agentsPage()
        shot("s-agents_dark")
        tap("Sign in")
        composeRule.onAllNodesWithText("Install").onFirst().performClick()
        tap("Gemini CLI")
        tap("Claude Code")
        assertEquals(listOf(AgentsEvent.SignIn("gemini"), AgentsEvent.Install("opencode"), AgentsEvent.Open("gemini")), agentEvents)
        assertEquals("its logins are on their own page", listOf("accounts"), opened)
    }

    @Test
    fun agentsLight() {
        agentsPage(dark = false)
        shot("s-agents_light")
    }

    @Test
    fun agentsInEveryOtherState() {
        agentsPage(AgentsUiState(studio, mixed))
        shot("s-agents_states_dark")
        composeRule.onNodeWithText("Needs Node.js on the computer").assertExists()
    }

    @Test
    fun agentsOnAPhoneThatCanOnlyWatch() {
        agentsPage(AgentsUiState(watched, agents), dark = false)
        shot("s-agents_watch_light")
        composeRule.onNodeWithText("Sign in").assertIsNotEnabled()
        tap("Ask for access")
        assertEquals(listOf("ask"), opened)
    }

    @Test
    fun agentsAtTwiceTheTextSize() {
        agentsPage(textScale = 2f)
        shot("s-agents_200_dark")
    }

    @Test
    @Config(qualifiers = NARROW)
    fun agentsOnANarrowPhone() {
        agentsPage()
        shot("s-agents_360_dark")
    }

    @Test
    fun agentsThatDidNotCome() {
        agentsPage(AgentsUiState(studio.copy(status = ComputerStatus.Offline), AgentsList.Failed))
        shot("s-agents_failed_dark")
        tap("Try again")
        assertEquals(listOf(AgentsEvent.Retry), agentEvents)
    }

    @Test
    fun anAgentWhoseSignInCannotBeSeenOffersIt() {
        agentsPage(AgentsUiState(studio, mixed, open = mixed.agents[1]))
        shot("agent-sheet_dark")
        composeRule.onNodeWithText("Troupe cannot see whether goose is signed in. Sign in if a chat with it asks for it.").assertExists()
        composeRule.onAllNodesWithText("Sign in")[1].performClick()
        assertEquals(listOf(AgentsEvent.SignIn("goose")), agentEvents)
    }

    @Test
    fun theWaysToSignIn() {
        signIn(SignInStep.Choose(listOf(SignInWay("code", "Use a device code", "Works from any device"), SignInWay("page", "Sign in with ChatGPT"))))
        shot("sign-in_choose_dark")
        tap("Use a device code")
        assertEquals(listOf<AgentsEvent>(AgentsEvent.InSignIn(SignInEvent.Pick("code"))), agentEvents)
    }

    @Test
    fun aDeviceCodeIsReadOutLetterByLetterAndCopied() {
        signIn(SignInStep.EnterCode("https://login.invalid/device", "Enter this code", "ABCD-1234"))
        shot("sign-in_code_dark")
        composeRule.onNodeWithContentDescription("A B C D - 1 2 3 4").assertExists()
        tap("Copy code")
        tap("Copy link")
        tap("Open sign-in page")
        assertEquals(listOf("ABCD-1234", "https://login.invalid/device"), copied)
        assertEquals(listOf("https://login.invalid/device"), opened)
        assertEquals(listOf<AgentsEvent>(AgentsEvent.InSignIn(SignInEvent.Opened)), agentEvents)
    }

    @Test
    fun theCodeOfThePageIsPasted() {
        signIn(SignInStep.PasteCode("https://login.invalid/start"), dark = false)
        shot("sign-in_paste_light")
        composeRule.onNodeWithText("Finish sign-in").assertDoesNotExist()
    }

    @Test
    fun aPastedAddressThatIsWrongSaysWhichOneIsRight() {
        signIn(SignInStep.PasteAddress("https://login.invalid/start", typed = "https://login.invalid", error = "Paste the address that starts with http://localhost or http://127.0.0.1."))
        shot("sign-in_address_dark")
        tap("Finish sign-in")
        assertEquals(listOf<AgentsEvent>(AgentsEvent.InSignIn(SignInEvent.Send)), agentEvents)
    }

    @Test
    fun aSignInThatFailedCanStartAgain() {
        signIn(SignInStep.Failed("The computer did not answer. Try again."))
        shot("sign-in_failed_dark")
        tap("Try again")
        assertEquals(listOf<AgentsEvent>(AgentsEvent.InSignIn(SignInEvent.Retry)), agentEvents)
    }

    @Test
    fun accounts() {
        accountsPage()
        shot("s-accounts_dark")
        composeRule.onNodeWithContentDescription("5-hour limit: 93%, resets 16:05").assertExists()
        tap("Use this")
        tap("Work")
        composeRule.onNodeWithContentDescription("Add an account").performClick()
        tap("Switch at the limit")
        assertEquals(
            listOf(
                AccountsEvent.Use(AccountProvider.Claude, "work"),
                AccountsEvent.Open(AccountProvider.Claude, "work"),
                AccountsEvent.StartAdd,
                AccountsEvent.SetSwitch(AccountProvider.Claude, false),
            ),
            accountEvents,
        )
    }

    @Test
    fun accountsLight() {
        accountsPage(dark = false)
        shot("s-accounts_light")
    }

    @Test
    fun accountsOnAPhoneThatCanOnlyWatch() {
        accountsPage(AccountsUiState(watched, accounts, canAdd = true))
        shot("s-accounts_watch_dark")
        composeRule.onNodeWithText("Use this").assertIsNotEnabled()
        composeRule.onNodeWithContentDescription("Add an account").assertDoesNotExist()
        composeRule.onNode(hasScrollToNodeAction()).performScrollToNode(hasText("Switch at the limit"))
        composeRule.onNode(isToggleable()).assertIsNotEnabled()
    }

    @Test
    fun accountsAtTwiceTheTextSize() {
        accountsPage(textScale = 2f)
        shot("s-accounts_200_dark")
    }

    @Test
    @Config(qualifiers = NARROW)
    fun accountsOnANarrowPhone() {
        accountsPage()
        shot("s-accounts_360_dark")
    }

    @Test
    fun accountsThatDoNotWorkSayWhy() {
        val list = AccountsList.Ready(
            listOf(
                ProviderAccountsUi(
                    AccountProvider.Claude,
                    logo("claude-acp"),
                    listOf(
                        SettingsAccount("default", "Personal", "Signed out, new chats use this", warns = true, isDefault = true, canUse = false, needsSignIn = true),
                        SettingsAccount("work", "Work", "Sign in again", warns = true, canUse = false, needsSignIn = true),
                        SettingsAccount("key", "Key", null, note = "This login has no limits to show."),
                        SettingsAccount("spare", "Spare", "Pro plan", windows = listOf(UsageLine("Weekly limit", "58%, resets Mon", 0.58f)), note = "Updated 3h ago"),
                    ),
                    switchesAtLimit = false,
                ),
            ),
        )
        accountsPage(AccountsUiState(studio, list, canAdd = true, notice = "Work is signed out. Sign in to it first."))
        shot("s-accounts_states_dark")
        composeRule.onAllNodesWithText("Sign in")[1].performClick()
        assertEquals(listOf<AccountsEvent>(AccountsEvent.SignIn(AccountProvider.Claude, "work")), accountEvents)
    }

    @Test
    fun anOlderComputerHasNoAccountsToShow() {
        accountsPage(AccountsUiState(studio, AccountsList.TooOld))
        shot("s-accounts_older_dark")
        composeRule.onNodeWithText("Troupe on Studio is too old to show accounts. Update it there.").assertExists()
    }

    @Test
    fun anAccountOpensWithWhatCanBeDone() {
        accountsPage(AccountsUiState(studio, accounts, AccountSheet.Open(AccountProvider.Claude, work)))
        shot("account-sheet_dark")
        tap("Rename")
        tap("Remove account")
        assertEquals(listOf(AccountsEvent.StartRename, AccountsEvent.AskRemove), accountEvents)
    }

    @Test
    fun theLoginOfTheAgentItselfCannotBeRemoved() {
        val own = accounts.providers.first().accounts.first()
        accountsPage(AccountsUiState(studio, accounts, AccountSheet.Open(AccountProvider.Claude, own)))
        composeRule.onNodeWithText("Remove account").assertDoesNotExist()
    }

    @Test
    fun anAccountIsAddedByNameNotByEmail() {
        accountsPage(AccountsUiState(studio, accounts, AccountSheet.Add(AccountProvider.entries, AccountProvider.Claude, "Team")))
        shot("account-add_dark")
        composeRule.onNodeWithText("Give it a short name. Troupe shows this name, never the email.").assertExists()
        composeRule.onNode(hasText("Codex") and isSelectable()).performClick()
        tap("Continue")
        assertEquals(listOf(AccountsEvent.PickProvider(AccountProvider.Codex), AccountsEvent.SaveName), accountEvents)
    }

    @Test
    fun aSuggestedNameCanBeWrittenOn() {
        var sheet by mutableStateOf(AccountSheet.Add(AccountProvider.entries, AccountProvider.Claude))
        draw(dark = true, textScale = 1f) {
            AccountsScreen(AccountsUiState(studio, accounts, sheet), onBack = {}, onAskForAccess = {}, onOpenUrl = {}, secrets = secrets) {
                if (it is AccountsEvent.NameChange) sheet = sheet.copy(name = it.name)
            }
        }
        val name = composeRule.onNodeWithContentDescription("Name")
        name.performClick()
        tap("Team")
        name.performTextInput(" 2")
        composeRule.runOnIdle { assertEquals("Team 2", sheet.name) }
    }

    @Test
    fun removingSaysWhatHappens() {
        val next = accounts.providers.first().accounts.first().copy(needsSignIn = true)
        accountsPage(AccountsUiState(studio, accounts, question = AccountQuestion.Remove(AccountProvider.Claude, work.copy(isDefault = true), projects = 2, next = next)))
        shot("account-remove_dark")
        composeRule.onNodeWithText("Remove Work?").assertExists()
        composeRule.onNodeWithText(
            "Studio signs out of this account and forgets the login. Its chats stay and go on with the account of their project. " +
                "A chat that is working on it now may stop. 2 projects move to the account new chats use. New chats then use “Personal”, which is signed out.",
        ).assertExists()
        tap("Cancel")
        tap("Remove")
        assertEquals(listOf(AccountsEvent.CloseQuestion, AccountsEvent.Confirm), accountEvents)
    }

    @Test
    fun switchingByItselfSaysWhatTheProviderThinksOfIt() {
        accountsPage(AccountsUiState(studio, accounts, question = AccountQuestion.SwitchAtLimit(AccountProvider.Claude)), dark = false)
        shot("account-switch_light")
        tap("Read more")
        tap("Turn on anyway")
        assertEquals(listOf("https://usetroupe.dev/docs/agent-setup/claude-accounts#risks-of-switching-accounts"), opened)
        assertEquals(listOf<AccountsEvent>(AccountsEvent.Confirm), accountEvents)
    }

    @Test
    fun subagents() {
        subagentsPage()
        shot("s-subs_dark")
        composeRule.onNodeWithContentDescription("More: Working at once").assertHeightIsAtLeast(44.dp).performClick()
        composeRule.onNodeWithContentDescription("Fewer: Levels deep").performClick()
        tap("Agents can start subagents")
        assertEquals(listOf(SubagentsEvent.SetAtOnce(5), SubagentsEvent.SetLevels(1), SubagentsEvent.SetOn(false)), subagentEvents)
    }

    @Test
    fun subagentsLight() {
        subagentsPage(dark = false)
        shot("s-subs_light")
    }

    @Test
    fun subagentsOffDimsTheRest() {
        subagentsPage(SubagentsUiState(studio, SubagentsPage.Ready(rules.copy(on = false, profiles = emptyList()))))
        shot("s-subs_off_dark")
        composeRule.onNode(isToggleable()).assertIsOff()
        composeRule.onNodeWithContentDescription("More: Working at once").assertIsNotEnabled()
    }

    @Test
    @Config(qualifiers = NARROW)
    fun subagentsOnANarrowPhone() {
        subagentsPage()
        shot("s-subs_360_dark")
    }

    @Test
    fun theCountsStopAtTheComputersLimits() {
        subagentsPage(SubagentsUiState(studio, SubagentsPage.Ready(rules.copy(atOnce = 8, levels = 1))))
        composeRule.onNodeWithContentDescription("More: Working at once").assertIsNotEnabled()
        composeRule.onNodeWithContentDescription("Fewer: Working at once").assertIsEnabled()
        composeRule.onNodeWithContentDescription("Fewer: Levels deep").assertIsNotEnabled()
        composeRule.onNodeWithText("A subagent may not start its own").assertExists()
    }

    @Test
    fun subagentsOnAPhoneThatCanOnlyWatch() {
        subagentsPage(SubagentsUiState(watched, SubagentsPage.Ready(rules)))
        shot("s-subs_watch_dark")
        composeRule.onNode(isToggleable()).assertIsNotEnabled()
        composeRule.onNodeWithContentDescription("More: Working at once").assertIsNotEnabled()
    }

    @Test
    fun subagentsThatNeedTheRightToApprove() {
        val why = "Turning this on needs the right to approve, and this phone does not have it on Studio. Turn it on there."
        subagentsPage(SubagentsUiState(studio, SubagentsPage.Ready(rules.copy(on = false)), notSaved = why), dark = false)
        shot("s-subs_approve_light")
        composeRule.onNodeWithText(why).assertExists()
    }

    @Test
    fun aPhoneThatMayNotApproveReadsItBeforeTheTap() {
        val why = "Turning this on needs the right to approve, and this phone does not have it on Studio. Turn it on there."
        val off = SubagentsPage.Ready(rules.copy(on = false, asksLess = true))
        var shown by mutableStateOf(SubagentsUiState(studio.copy(mayApprove = false), off))
        draw(dark = true, textScale = 1f) { SubagentsScreen(shown, onBack = {}, onAskForAccess = {}) {} }
        composeRule.onNodeWithText(why).assertIsDisplayed()
        shown = shown.copy(notSaved = why)
        composeRule.onNodeWithText(why).assertIsDisplayed()

        shown = SubagentsUiState(studio, off)
        composeRule.onNodeWithText(why).assertDoesNotExist()
        shown = SubagentsUiState(studio.copy(mayApprove = false), SubagentsPage.Ready(rules.copy(on = false)))
        composeRule.onNodeWithText(why).assertDoesNotExist()
        shown = SubagentsUiState(studio.copy(mayApprove = false), SubagentsPage.Ready(rules.copy(asksLess = true)))
        composeRule.onNodeWithText(why).assertDoesNotExist()
    }

    @Test
    fun subagentsAtTwiceTheTextSize() {
        subagentsPage(textScale = 2f)
        shot("s-subs_200_dark")
    }

    @Test
    fun subagentsOnAnOlderComputer() {
        subagentsPage(SubagentsUiState(studio, SubagentsPage.TooOld))
        shot("s-subs_older_dark")
        composeRule.onNodeWithText("Troupe on Studio is too old for this page, or runs without subagents.").assertExists()
    }

    @Test
    fun noLinkCodeOrNameReachesALogLine() {
        val shown = listOf(
            SignInStep.PasteCode("https://login.invalid/s3cret", typed = "s3cret"),
            SignInStep.PasteAddress("https://login.invalid/s3cret", typed = "s3cret"),
            SignInStep.EnterCode("https://login.invalid/s3cret", "s3cret", "s3cret"),
            SignInEvent.Typed("s3cret"),
            SignInUi("Codex", "Studio", "s3cret"),
            SettingsAccount("a", "s3cret", null),
            AccountSheet.Rename(AccountProvider.Claude, "a", "s3cret"),
            AccountsEvent.NameChange("s3cret"),
        )
        shown.forEach { assertFalse(it.toString(), "s3cret" in it.toString()) }
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun onTheSmallestPhone() = everyPage("320", textScale = 1f)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun atOneAndAHalfTheTextSize() = everyPage("150", textScale = 1.5f)

    private val pages: Map<String, @Composable () -> Unit> = mapOf(
        "agents" to @Composable { AgentsScreen(AgentsUiState(studio, mixed), onBack = {}, onOpenAccounts = {}, onAskForAccess = {}, secrets = secrets) {} },
        "accounts" to @Composable { AccountsScreen(AccountsUiState(studio, accounts, canAdd = true), onBack = {}, onAskForAccess = {}, onOpenUrl = {}, secrets = secrets) {} },
        "subagents" to @Composable { SubagentsScreen(SubagentsUiState(studio, SubagentsPage.Ready(rules)), onBack = {}, onAskForAccess = {}) {} },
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
