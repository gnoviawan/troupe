package dev.usetroupe.android.core.model

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull

/** The account requests and replies against the frames recorded from the host, for each provider. */
class AccountsGoldenTest {
    @Test
    fun `every account request has the host's name and payload`() {
        val seen = mutableListOf<String>()
        for (provider in AccountProvider.entries) {
            val m = provider.methods
            for (method in listOf(m.listAccounts, m.listUsage, m.setDefault, m.setProjectAccount, m.setChatAccount, m.setAutoSwitch, m.setResume, m.add, m.rename, m.remove)) {
                roundTrip(method)
                seen += method.type.value
            }
        }
        assertEquals(
            listOf(
                "list_claude_accounts", "list_claude_usage", "set_default_claude_account", "set_project_claude_account", "set_chat_claude_account",
                "set_claude_auto_switch", "set_claude_resume", "add_claude_account", "rename_claude_account", "remove_claude_account",
                "list_codex_accounts", "list_codex_usage", "set_default_codex_account", "set_project_codex_account", "set_chat_codex_account",
                "set_codex_auto_switch", "set_codex_resume", "add_codex_account", "rename_codex_account", "remove_codex_account",
                "list_antigravity_accounts", "list_antigravity_usage", "set_default_antigravity_account", "set_project_antigravity_account",
                "set_chat_antigravity_account", "set_antigravity_auto_switch", "set_antigravity_resume", "add_antigravity_account",
                "rename_antigravity_account", "remove_antigravity_account",
            ),
            seen,
        )
    }

    @Test
    fun `every sign-in request has the host's name and payload`() {
        roundTrip(AccountSignInMethods.StartClaudeLink)
        roundTrip(AccountSignInMethods.FinishClaudeLink)
        roundTrip(AccountSignInMethods.CancelClaude)
        roundTrip(AccountSignInMethods.StartCodex)
        roundTrip(AccountSignInMethods.StartAntigravity)
        roundTrip(CheckAntigravityUsage)
    }

    @Test
    fun `an account list of each provider`() {
        val claude = reply("list_claude_accounts", AccountProvider.Claude.methods.listAccounts)
        assertEquals(AccountEntry(AccountId("default"), "Default", builtin = true, signedIn = true), claude.accounts.single())
        assertEquals(AccountId("default"), claude.defaultAccountId)
        assertEquals(true, claude.autoSwitch)
        val codex = reply("list_codex_accounts", AccountProvider.Codex.methods.listAccounts)
        assertEquals(false, codex.accounts.single().signedIn)
        val antigravity = reply("list_antigravity_accounts", AccountProvider.Antigravity.methods.listAccounts)
        assertEquals(false, antigravity.accounts.single().signedIn)
    }

    @Test
    fun `a usage read of each provider`() {
        val claude = reply("list_claude_usage", AccountProvider.Claude.methods.listUsage).usage.single()
        assertEquals(AccountUsageStatus.Error, claude.status)
        assertEquals("Install Claude Agent ACP to read usage", claude.message)
        assertEquals(1795449268720, claude.checkedAt)
        val codex = reply("list_codex_usage", AccountProvider.Codex.methods.listUsage).usage.single()
        assertEquals(AccountUsageStatus.SignedOut, codex.status)
        assertNull(codex.planType)
        assertEquals(AccountUsageStatus.SignedOut, reply("list_antigravity_usage", AccountProvider.Antigravity.methods.listUsage).usage.single().status)
    }

    @Test
    fun `the replies of the changes`() {
        assertEquals(AccountId("7ae793aa15df4d6e908339762260506c"), reply("add_claude_account", AccountProvider.Claude.methods.add).id)
        assertEquals(RemovedAccount(), reply("remove_codex_account", AccountProvider.Codex.methods.remove))
        assertEquals(true, reply("set_chat_claude_account", AccountProvider.Claude.methods.setChatAccount).applied)
        assertFalse(reply("cancel_claude_login", AccountSignInMethods.CancelClaude).cancelled)
    }

    @Test
    fun `a name and a sign-in code stay out of toString`() {
        assertEquals("AccountEntry(id=a1, builtin=false, signedIn=true)", AccountEntry(AccountId("a1"), "me@example.com", signedIn = true).toString())
        assertEquals("ClaudeLoginCode(accountId=a1)", ClaudeLoginCode(AccountId("a1"), "secret").toString())
        assertEquals("ClaudeLoginLink", ClaudeLoginLink("https://example.com/?state=secret").toString())
        val action = LimitAction(SessionId("s1"), "failed", reason = "The Claude account \"me@example.com\" is not signed in.")
        assertEquals("LimitAction(sessionId=s1, action=failed, at=null, to=null)", action.toString())
        val usage = AccountUsageEntry(AccountId("a1"), AccountUsageStatus.Error, message = "me@example.com has no plan")
        assertEquals("AccountUsageEntry(accountId=a1, status=Error, checkedAt=0)", usage.toString())
        val event = SessionEvents.decode(WsEventType("claude_limit_action"), TroupeJson.parseToJsonElement("""{"to":{"id":"a1","name":"me@example.com"}}"""))
        assertEquals("Unknown(type=claude_limit_action)", event.toString())
    }

    private fun <P, R> roundTrip(method: WsMethod<P, R>) {
        val label = method.type.value
        val recorded = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, label))
        assertEquals(label, recorded.type.value)
        assertSamePayload(label, recorded.payload, method.request(recorded.id, method.decodePayload(recorded)).payload)
    }

    private fun <P, R> reply(label: String, method: WsMethod<P, R>): R =
        method.decodeReply(WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, label).toString()) as WsReply.Ok)
}
