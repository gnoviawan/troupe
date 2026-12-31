package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.fakes.AccountFrames
import dev.usetroupe.android.fakes.AccountFrames.account
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.ScriptedHost
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.accounts.AccountQuestion
import dev.usetroupe.android.feature.settings.accounts.AccountSheet
import dev.usetroupe.android.feature.settings.accounts.AccountsEvent
import dev.usetroupe.android.feature.settings.accounts.AccountsList
import dev.usetroupe.android.feature.settings.accounts.ProjectAccountsEvent
import dev.usetroupe.android.feature.settings.accounts.ProviderAccountsUi
import dev.usetroupe.android.feature.settings.accounts.UsageLine
import dev.usetroupe.android.feature.settings.agents.SignInEvent
import dev.usetroupe.android.feature.settings.agents.SignInStep
import dev.usetroupe.android.session.HostWorkspace
import java.util.Locale
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The model of Settings, Accounts and usage, over a computer that answers on the wire. */
@OptIn(ExperimentalCoroutinesApi::class)
class AccountsViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val claude = AccountProvider.Claude
    private val computer = MutableStateFlow<SettingsComputer?>(SettingsComputer(Fixtures.HOST_A, "Studio", ComputerStatus.Online, inUse = true))
    private val workspace = MutableStateFlow<HostWorkspace?>(null)

    private fun TestScope.open(host: ScriptedHost, clock: () -> Long = { AccountFrames.NOW }): AccountsViewModel {
        workspace.value = host.workspace(backgroundScope, now = AccountFrames.NOW)
        val vm = AccountsViewModel(workspace, computer, clock)
        backgroundScope.launch { vm.state.collect {} }
        runCurrent()
        return vm
    }

    private val AccountsViewModel.providers: List<ProviderAccountsUi> get() = (state.value.list as AccountsList.Ready).providers

    private fun TestScope.tell(vm: AccountsViewModel, vararg events: AccountsEvent) = events.forEach {
        vm.onEvent(it)
        runCurrent()
    }

    @Test
    fun eachAccountSaysItsPlanItsUsageAndWhichOneNewChatsUse() = runTest(main.dispatcher) {
        val vm = open(AccountFrames.studio())
        assertEquals("nobody signed in to the third", listOf("Claude", "Codex"), vm.providers.map { it.provider.label })
        val (personal, work) = vm.providers.first().accounts
        assertEquals("Max plan, new chats use this", personal.says)
        assertEquals("Pro plan", work.says)
        assertEquals(listOf("5-hour limit", "Weekly limit"), work.windows.map { it.title })
        assertEquals(listOf(true, false), work.windows.map { it.warns })
        assertEquals(listOf(false, false), personal.windows.map { it.warns })
        assertNull("one account has no next one", vm.providers.last().switchesAtLimit)
        assertEquals("New chats use this", vm.providers.last().accounts.single().says)
        assertTrue(vm.state.value.canAdd)
    }

    @Test
    fun aResetIsATimeWithinADayAndADayAfterThat() {
        fun at(ms: Long) = AccountsMapping.resetTime(ms, AccountFrames.NOW, TimeZone.UTC, Locale.GERMANY)
        assertEquals("18:40", at(1_798_396_800_000))
        assertEquals("Do", at(1_798_707_600_000).trimEnd('.'))
        assertEquals("16 Jan.", at(AccountFrames.NOW + 20 * 86_400_000L))
    }

    @Test
    fun aComputerWithoutTheAgentSaysWhatToInstall() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer(
            claude.methods.listUsage.type.value,
            """{"usage":[{"accountId":"default","status":"error","windows":[],"checkedAt":1798383500000,"message":"Install Claude Agent ACP to read usage"}]}""",
        )
        assertEquals(
            "Claude Code is not installed on this computer. Install it under Agents to see how much is used.",
            open(host).providers.first().accounts.first().note,
        )
    }

    @Test
    fun aWindowThatIsOverCountsNothing() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer(claude.methods.listUsage.type.value, """{"usage":[${AccountFrames.claudeUsage("default", "max", 88.0, "2026-12-27T14:00:00Z", 34.0, "2026-12-31T09:00:00Z")}]}""")
        assertEquals(UsageLine("5-hour limit", "Started again", 0f), open(host).providers.first().accounts.first().windows.first())
    }

    @Test
    fun aWindowThatStartsAgainWhileThePageIsOpenSaysSo() = runTest(main.dispatcher) {
        // The first test's 5-hour window of Work starts again at 16:05, 65 minutes after NOW.
        val vm = open(AccountFrames.studio()) { AccountFrames.NOW + testScheduler.currentTime }
        fun work() = vm.providers.first().accounts[1].windows.first()
        assertTrue(work().says, work().says.startsWith("93%, resets "))
        advanceTimeBy(66 * 60_000L)
        runCurrent()
        assertEquals(UsageLine("5-hour limit", "Started again", 0f), work())
    }

    @Test
    fun usageThatWasReadLongAgoSaysHowLong() = runTest(main.dispatcher) {
        fun note(later: Long) = AccountFrames.studio().let { host -> open(host) { AccountFrames.NOW + later }.providers.first().accounts.first().note }
        assertNull("read a minute ago", note(0))
        assertEquals("Updated 3h ago", note(3 * 3_600_000L))
        assertEquals("Updated 2d ago", note(2 * 86_400_000L))
    }

    @Test
    fun anotherAccountTakesTheNewChats() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.answer("set_default_claude_account", "{}")
        host.answer("list_claude_accounts", AccountFrames.accounts(account("default", "Personal"), account("work", "Work"), default = "work"))
        tell(vm, AccountsEvent.Use(claude, "work"))
        assertEquals(listOf("""{"accountId":"work"}"""), host.payloads("set_default_claude_account"))
        assertEquals(listOf(false, true), vm.providers.first().accounts.map { it.isDefault })
    }

    @Test
    fun aRefusalIsSaidAndIsGoneOnTheNextVisitAlsoWhenItComesLate() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.refuse("set_default_claude_account", "claude_account_signed_out", "Work is signed out. Sign in to it first.")
        tell(vm, AccountsEvent.Use(claude, "work"))
        assertEquals("Work is signed out. Sign in to it first.", vm.state.value.notice)

        host.hold("set_default_claude_account")
        tell(vm, AccountsEvent.Use(claude, "work"))
        vm.onOpened()
        host.release("set_default_claude_account")
        runCurrent()
        assertNull(vm.state.value.notice)
    }

    @Test
    fun switchingByItselfAsksFirstAndTurningItOffDoesNot() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.answer("set_claude_auto_switch", "{}")
        tell(vm, AccountsEvent.SetSwitch(claude, true))
        assertEquals(AccountQuestion.SwitchAtLimit(claude), vm.state.value.question)
        assertTrue(host.payloads("set_claude_auto_switch").isEmpty())
        tell(vm, AccountsEvent.Confirm, AccountsEvent.SetSwitch(claude, false))
        assertNull(vm.state.value.question)
        assertEquals(listOf("""{"enabled":true}""", """{"enabled":false}"""), host.payloads("set_claude_auto_switch"))
    }

    @Test
    fun removingAsksWithWhatHappensToProjectsAndNewChats() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        host.answer(
            "list_claude_accounts",
            AccountFrames.accounts(account("default", "Personal", signedIn = false), account("work", "Work"), default = "work", projects = "\"p-web\":\"work\""),
        )
        host.answer("projects.list", "[]")
        val vm = open(host)
        host.answer("remove_claude_account", """{"movedProjectIds":["p-web"]}""")
        tell(vm, AccountsEvent.Open(claude, "work"), AccountsEvent.AskRemove)
        val question = vm.state.value.question as AccountQuestion.Remove
        assertEquals("Work", question.account.name)
        assertEquals("Personal" to true, question.next?.let { it.name to it.needsSignIn })
        assertNull(vm.state.value.sheet)

        tell(vm, AccountsEvent.CloseQuestion)
        assertTrue("Cancel removes nothing", host.payloads("remove_claude_account").isEmpty())
        tell(vm, AccountsEvent.Open(claude, "work"), AccountsEvent.AskRemove, AccountsEvent.Confirm)
        assertEquals(listOf("""{"accountId":"work"}"""), host.payloads("remove_claude_account"))
    }

    @Test
    fun anAccountIsAddedAndSignedInWithTheCodeOfThePage() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.answer("add_claude_account", """{"id":"team","name":"Team"}""")
        host.answer("start_claude_link_login", """{"url":"https://login.invalid/start"}""")
        host.answer("cancel_claude_login", """{"cancelled":true}""")
        host.answer("list_claude_accounts", AccountFrames.accounts(account("default", "Personal"), account("work", "Work"), account("team", "Team")))
        tell(vm, AccountsEvent.StartAdd, AccountsEvent.SaveName)
        assertEquals("Enter a name.", (vm.state.value.sheet as AccountSheet.Add).error)
        tell(vm, AccountsEvent.NameChange("Team "), AccountsEvent.SaveName)
        assertEquals(listOf("""{"name":"Team"}"""), host.payloads("add_claude_account"))
        assertNull(vm.state.value.sheet)
        assertEquals("Team", vm.state.value.signIn?.account)
        assertEquals("https://login.invalid/start", (vm.state.value.signIn?.step as SignInStep.PasteCode).url)

        fun send(text: String) = tell(vm, AccountsEvent.InSignIn(SignInEvent.Typed(text)), AccountsEvent.InSignIn(SignInEvent.Send))
        fun error() = (vm.state.value.signIn?.step as SignInStep.PasteCode).error
        send(" ")
        assertEquals("Paste the code first.", error())
        host.refuse("finish_claude_link_login", "claude_login_code_incomplete", "short")
        send("abc")
        assertEquals("The code is not complete. Copy all of it.", error())
        host.answer("finish_claude_link_login", "{}")
        send("abc#\n def")
        assertEquals("""{"accountId":"team","code":"abc#def"}""", host.payloads("finish_claude_link_login").last())
        assertNull(vm.state.value.signIn)
        assertTrue("it ended by itself", host.payloads("cancel_claude_login").isEmpty())
        assertTrue("the default works", host.payloads("set_default_claude_account").isEmpty())
    }

    @Test
    fun addingAgainAfterALostAnswerAddsNoSecondAccount() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.lose("add_claude_account")
        tell(vm, AccountsEvent.StartAdd, AccountsEvent.NameChange("Team"), AccountsEvent.SaveName)
        assertEquals("The computer did not answer. Try again.", (vm.state.value.sheet as AccountSheet.Add).error)
        host.answer("add_claude_account", """{"id":"team","name":"Team"}""")
        host.answer("list_claude_accounts", AccountFrames.accounts(account("default", "Personal"), account("team", "Team")))
        tell(vm, AccountsEvent.SaveName)
        assertNull(vm.state.value.sheet)
        assertEquals("the computer answers a resend with the account it added", 1, host.commandIds("add_claude_account").toSet().size)

        tell(vm, AccountsEvent.InSignIn(SignInEvent.Close), AccountsEvent.StartAdd, AccountsEvent.NameChange("Team"), AccountsEvent.SaveName)
        assertEquals("a new form is a new account", 2, host.commandIds("add_claude_account").toSet().size)
    }

    @Test
    fun aLinkThatIsNotUsedIsCalledOff() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.answer("start_claude_link_login", """{"url":"https://login.invalid/start"}""")
        host.answer("cancel_claude_login", """{"cancelled":true}""")
        tell(vm, AccountsEvent.SignIn(claude, "work"), AccountsEvent.InSignIn(SignInEvent.Close))
        assertNull(vm.state.value.signIn)
        assertEquals(listOf("""{"accountId":"work"}"""), host.payloads("cancel_claude_login"))
    }

    @Test
    fun theFirstWorkingLoginTakesTheNewChats() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.answer("start_claude_link_login", """{"url":"https://login.invalid/start"}""")
        host.answer("finish_claude_link_login", "{}")
        host.answer("set_default_claude_account", "{}")
        host.answer("list_claude_accounts", AccountFrames.accounts(account("default", "Default", signedIn = false), account("work", "Work")))
        tell(vm, AccountsEvent.SignIn(claude, "work"), AccountsEvent.InSignIn(SignInEvent.Typed("abc#def")), AccountsEvent.InSignIn(SignInEvent.Send))
        assertEquals(listOf("""{"accountId":"work"}"""), host.payloads("set_default_claude_account"))
    }

    @Test
    fun aNameIsChangedAndARefusalStaysInTheSheet() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        val vm = open(host)
        host.refuse("rename_claude_account", "not_found", "An account is named that already.")
        tell(vm, AccountsEvent.Open(claude, "work"), AccountsEvent.StartRename, AccountsEvent.NameChange("Personal"), AccountsEvent.SaveName)
        assertEquals("An account is named that already.", (vm.state.value.sheet as AccountSheet.Rename).error)
        host.answer("rename_claude_account", "{}")
        tell(vm, AccountsEvent.NameChange("Client"), AccountsEvent.SaveName)
        assertNull(vm.state.value.sheet)
        assertEquals("""{"accountId":"work","name":"Client"}""", host.payloads("rename_claude_account").last())
    }

    @Test
    fun whatIsOpenHasNothingToSayAboutTheNextComputer() = runTest(main.dispatcher) {
        val vm = open(AccountFrames.studio())
        tell(vm, AccountsEvent.Open(claude, "work"))
        computer.value = SettingsComputer(Fixtures.HOST_B, "Laptop", ComputerStatus.Online, inUse = true)
        runCurrent()
        assertEquals(AccountsList.Loading, vm.state.value.list)
        workspace.value = ScriptedHost().workspace(backgroundScope, Fixtures.HOST_B)
        runCurrent()
        assertNull(vm.state.value.sheet)
        assertEquals("it knows no accounts", AccountsList.TooOld, vm.state.value.list)
        assertFalse(vm.state.value.canAdd)
    }

    @Test
    fun aProjectPicksItsOwnAccountAndGoesBackToTheDefault() = runTest(main.dispatcher) {
        val host = AccountFrames.studio()
        workspace.value = host.workspace(backgroundScope, now = AccountFrames.NOW)
        val vm = ProjectAccountsViewModel(workspace, clock = { AccountFrames.NOW })
        backgroundScope.launch { vm.state.collect {} }
        vm.show("p-web")
        runCurrent()
        assertEquals("Codex has one account", listOf(claude), vm.state.value.rows.map { it.provider })
        assertNull(vm.state.value.rows.single().own)

        host.answer("set_project_claude_account", """{"applied":true}""")
        host.answer("list_claude_accounts", AccountFrames.accounts(account("default", "Personal"), account("work", "Work"), projects = "\"p-web\":\"work\""))
        vm.onEvent(ProjectAccountsEvent.Open(claude))
        vm.onEvent(ProjectAccountsEvent.Pick(claude, "work"))
        runCurrent()
        assertNull(vm.state.value.open)
        assertEquals("Work", vm.state.value.rows.single().own?.name)
        vm.onEvent(ProjectAccountsEvent.Pick(claude, null))
        runCurrent()
        assertEquals(listOf("""{"projectId":"p-web","accountId":"work"}""", """{"projectId":"p-web"}"""), host.payloads("set_project_claude_account"))
        vm.show("p-api")
        runCurrent()
        assertNull("another project", vm.state.value.rows.single().own)
    }
}
