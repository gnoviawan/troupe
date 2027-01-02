package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.model.AccountProvider

/** Replies of a computer with agents and accounts. The names are made up. */
object AccountFrames {
    /** 2026-12-27 15:00 UTC. */
    const val NOW = 1_798_383_600_000

    fun agent(id: String, name: String, status: String = "ready", runtime: String = "npx") =
        """{"id":"$id","name":"$name","version":"1.2.0","description":"About $name","source":"registry",
            "distribution":{"$runtime":{"package":"$id@1.2.0"}},"runtimeRequirements":["$runtime"],"status":"$status","platformTargets":[]}"""

    fun catalog(vararg agents: String) =
        """{"host":{"os":"linux","arch":"x86_64","runtimes":{"npx":true,"uvx":true}},"agents":[${agents.joinToString(",")}]}"""

    fun stored(vararg ids: String) =
        """{"value":{"_version":1,"data":[${ids.joinToString(",") { """{"id":"acp-registry:$it","configId":"acp-registry:$it","name":"$it","command":"npx","args":["-y","$it"]}""" }}]},"revision":1}"""

    fun account(id: String, name: String, signedIn: Boolean = true) =
        """{"id":"$id","name":"$name","builtin":${id == "default"},"signedIn":$signedIn}"""

    fun accounts(vararg accounts: String, default: String = "default", projects: String = "", autoSwitch: Boolean = false) =
        """{"accounts":[${accounts.joinToString(",")}],"defaultAccountId":"$default","projectAccounts":{$projects},"chatAccounts":{},"autoSwitch":$autoSwitch}"""

    fun claudeUsage(id: String, plan: String, session: Double, resetsAt: String, weekly: Double, weeklyResetsAt: String) =
        """{"accountId":"$id","status":"ok","subscriptionType":"$plan","windows":[
            {"kind":"session","percent":$session,"resetsAt":"$resetsAt"},{"kind":"weekly_all","percent":$weekly,"resetsAt":"$weeklyResetsAt"}],
            "checkedAt":1798383500000,"message":null}"""

    const val SPAWNED = """{"agentId":"agent-sign-in","capabilities":{},"hostAuthReady":false,"authMethods":[METHODS]}"""

    fun spawned(vararg methods: String) = SPAWNED.replace("METHODS", methods.joinToString(",") { """{"id":"$it","name":"Way $it","type":"agent"}""" })

    /** Claude with two accounts, Codex with one, Gemini that is signed in somewhere this app cannot see, and one to install. */
    fun studio() = ScriptedHost(
        mutableMapOf(
            "store_read" to stored("claude-acp", "codex-acp", "gemini"),
            "list_agents" to "[]",
            "list_acp_catalog" to catalog(
                agent("claude-acp", "Claude Code"),
                agent("codex-acp", "Codex"),
                agent("gemini", "Gemini CLI"),
                agent("opencode", "OpenCode", status = "install-required"),
                agent("python-agent", "Python Agent", status = "needs-runtime", runtime = "uvx"),
            ),
            AccountProvider.Claude.methods.listAccounts.type.value to accounts(account("default", "Personal"), account("work", "Work")),
            AccountProvider.Claude.methods.listUsage.type.value to """{"usage":[
                ${claudeUsage("default", "max", 71.0, "2026-12-27T18:40:00Z", 34.0, "2026-12-31T09:00:00Z")},
                ${claudeUsage("work", "pro", 93.0, "2026-12-27T16:05:00Z", 58.0, "2026-12-28T20:00:00Z")}]}""",
            AccountProvider.Codex.methods.listAccounts.type.value to accounts(account("default", "Default")),
            AccountProvider.Codex.methods.listUsage.type.value to """{"usage":[]}""",
            AccountProvider.Antigravity.methods.listAccounts.type.value to accounts(account("default", "Default", signedIn = false)),
            AccountProvider.Antigravity.methods.listUsage.type.value to """{"usage":[]}""",
            "subagent_settings_get" to subagents(),
        ),
    )

    fun subagents(enabled: Boolean = true, atOnce: Int = 4, levels: Int = 2) =
        """{"enabled":$enabled,"maxRunning":$atOnce,"maxDepth":$levels,"agents":[],"profiles":[
            {"id":"claude-acp","agentId":"claude-acp","agentName":"Claude Code","enabled":true,"model":null,"mode":null,"configOptions":{},"approvals":"ask","description":null,"implicit":true},
            {"id":"reviewer","agentId":"codex-acp","agentName":"Codex","enabled":true,"model":"small","mode":null,"configOptions":{},"approvals":"allowAll","description":null,"implicit":false}]}"""
}
