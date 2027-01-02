package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AcpCatalog
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsMethod
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent

/**
 * Account replies as the host writes them. Shapes and field names are those of
 * `crates/troupe-protocol/fixtures/ws-reply.json`; the windows follow
 * `src-tauri/src/acp/{claude,codex,antigravity}_accounts/usage.rs`, which the recorded host had none of.
 */
object AccountFrames {
    val DEFAULT = AccountId("default")
    val WORK = AccountId("7ae793aa15df4d6e908339762260506c")
    val SPARE = AccountId("d95059abc8e346f0ada31c2e109f7a29")

    /** 2026-12-27 15:00 UTC. */
    const val NOW = 1_798_383_600_000

    /** 2026-12-27 18:40 UTC, the 5-hour reset in every frame below. */
    const val RESET = 1_798_396_800_000

    /** 2026-12-31 09:00 UTC, the weekly one. */
    const val WEEKLY_RESET = 1_798_707_600_000

    fun accounts(default: String = "default", projects: String = "", chats: String = "", autoSwitch: Boolean = false): String =
        """{"accounts":[{"id":"default","name":"Personal","builtin":true,"signedIn":true},""" +
            """{"id":"7ae793aa15df4d6e908339762260506c","name":"Work","builtin":false,"signedIn":true},""" +
            """{"id":"d95059abc8e346f0ada31c2e109f7a29","name":"Spare","builtin":false,"signedIn":true}],""" +
            """"defaultAccountId":"$default","projectAccounts":{$projects},"chatAccounts":{$chats},"autoSwitch":$autoSwitch}"""

    /** Personal is out of its 5-hour window, Work has used 71%, Spare 12%. */
    const val CLAUDE_USAGE =
        """{"usage":[{"accountId":"default","status":"ok","subscriptionType":"max","windows":[""" +
            """{"kind":"session","group":"session","scope":null,"percent":100.0,"resetsAt":"2026-12-27T18:40:00Z","severity":"critical"},""" +
            """{"kind":"weekly_all","group":"weekly","scope":null,"percent":38.0,"resetsAt":"2026-12-31T09:00:00+00:00","severity":"normal"},""" +
            """{"kind":"weekly_scoped","group":"weekly","scope":"Opus","percent":84.5,"resetsAt":"2026-12-31T09:00:00Z","severity":"warning"}],""" +
            """"checkedAt":1798383500000,"message":null},""" +
            """{"accountId":"7ae793aa15df4d6e908339762260506c","status":"ok","subscriptionType":"pro","windows":[""" +
            """{"kind":"session","group":"session","scope":null,"percent":71.0,"resetsAt":"2026-12-27T18:40:00Z","severity":"normal"}],"checkedAt":1798383500000,"message":null},""" +
            """{"accountId":"d95059abc8e346f0ada31c2e109f7a29","status":"ok","subscriptionType":"pro","windows":[""" +
            """{"kind":"session","group":"session","scope":null,"percent":12.0,"resetsAt":null,"severity":"normal"}],"checkedAt":1798383500000,"message":null}]}"""

    const val CODEX_ACCOUNTS =
        """{"accounts":[{"id":"default","name":"Default","builtin":true,"signedIn":true}],"defaultAccountId":"default","projectAccounts":{},"chatAccounts":{},"autoSwitch":true}"""

    const val CODEX_USAGE =
        """{"usage":[{"accountId":"default","status":"ok","planType":"plus","windows":[""" +
            """{"kind":"session","percent":12.0,"resetsAt":"2026-12-27T18:40:00Z","windowDurationMins":300},""" +
            """{"kind":"weekly","percent":80.0,"resetsAt":"2026-12-31T09:00:00Z","windowDurationMins":10080}],"checkedAt":1798383500000,"message":null}]}"""

    const val ANTIGRAVITY_USAGE =
        """{"usage":[{"accountId":"default","status":"ok","planType":"pro","windows":[""" +
            """{"kind":"model","label":"Gemini Models · Weekly Limit Remaining","modelId":"gemini-weekly","percent":35.0,"resetsAt":"2026-12-31T09:00:00Z"}],"checkedAt":1798383500000,"message":null}]}"""

    /** `ws-reply.json` `list_antigravity_accounts`: a provider nobody signed in to. */
    const val ANTIGRAVITY_EMPTY =
        """{"accounts":[{"id":"default","name":"Default","builtin":true,"signedIn":false}],"defaultAccountId":"default","projectAccounts":{},"chatAccounts":{},"autoSwitch":true}"""

    /** `ws-reply.json` `list_antigravity_usage`. */
    const val ANTIGRAVITY_SIGNED_OUT =
        """{"usage":[{"accountId":"default","status":"signed_out","planType":null,"windows":[],"checkedAt":1795449271365,"message":null}]}"""

    fun <R> decode(method: WsMethod<*, R>, json: String): R = TroupeJson.decodeFromJsonElement(method.replySerializer, Fixtures.json(json))

    fun usage(provider: AccountProvider, json: String) = decode(provider.methods.listUsage, json).usage.associateBy { it.accountId }
}

/** Answers [method] with a literal reply payload. */
fun <R : Any> FakeHostLink.answer(method: WsMethod<*, R>, json: String) = respond(method.type, AccountFrames.decode(method, json))

/** The account classes over a [FakeHostLink] whose project chat [CHAT_ID] runs on [provider]'s agent. */
class AccountHost(
    val link: FakeHostLink,
    val accounts: AccountsRepository,
    val agents: AgentsRepository,
    val chats: ChatsRepository,
    val transcripts: TranscriptRepository,
    val actions: ChatActions,
    val limits: ChatLimits,
    val moves: AccountMoves,
) {
    fun frames(types: Set<String>): List<String> = link.calls.map { it.type }.filter { it in types }
}

/** [scope] is the one of the computer; a test that cancels it drops the computer. */
fun TestScope.accountHost(
    provider: AccountProvider = AccountProvider.Claude,
    scope: CoroutineScope = backgroundScope,
    clock: () -> Long = { AccountFrames.NOW },
    configure: FakeHostLink.() -> Unit = {},
): AccountHost {
    val link = FakeHostLink()
    link.respond(WsRequestType.ListAgents, Fixtures.agents(agentRow(Fixtures.AGENT, Fixtures.CHAT, provider)))
    link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(Fixtures.LIST_SESSIONS.replace("config:fake-longrun", "config:${provider.configId}")))
    link.respond(
        WsRequestType.StoreRead,
        StoreReadReply(
            Fixtures.json("""{"_version":1,"data":[{"id":"${provider.configId}","configId":"${provider.configId}","name":"${provider.label}","command":"npx","args":["-y","agent"]}]}"""),
            revision = 1,
        ),
    )
    link.respond(
        WsRequestType.ListAcpCatalog,
        TroupeJson.decodeFromJsonElement(
            AcpCatalog.serializer(),
            Fixtures.json(
                """{"host":{"os":"linux","arch":"x86_64","runtimes":{"npx":true,"uvx":true,"node":true}},"agents":[{"id":"${provider.configId.removePrefix(REGISTRY_PREFIX)}",""" +
                    """"name":"${provider.label}","version":"1.0.0","description":"","source":"bundled","distribution":{"npx":{"package":"agent@1.0.0"}},""" +
                    """"runtimeRequirements":["npx"],"status":"ready","platformTargets":[]}]}""",
            ),
        ),
    )
    link.on(WsRequestType.GetSessionPayloadTail) {
        WsResult.Ok(MaterializedSessionPayload(SessionPayloadMetadata(SessionId(Fixtures.CHAT), messageCount = 0, lastSeq = 1), messages = emptyList()))
    }
    link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY.replace(Fixtures.AGENT, NEW_AGENT)))
    link.respond(WsRequestType.LoadSession, SessionReopenOutcome())
    link.respond(WsRequestType.CloseSession, Empty)
    link.respond(WsRequestType.KillAgent, Empty)
    link.answer(provider.methods.listAccounts, AccountFrames.accounts())
    link.answer(provider.methods.listUsage, if (provider == AccountProvider.Claude) AccountFrames.CLAUDE_USAGE else """{"usage":[]}""")
    link.configure()
    var ids = 0
    val idFactory = { "id-${ids++}" }
    val agents = AgentsRepository(link, scope)
    val picker = PickerRepository(link, scope)
    val chats = ChatsRepository(link, scope)
    val transcripts = TranscriptRepository(link, "host", scope, clock = clock, compute = UnconfinedTestDispatcher(testScheduler))
    val actions = ChatActions(
        link, agents, picker, scope, idFactory = idFactory, chats = chats,
        turnEnds = transcripts.turnEnds,
        hostBusy = { id -> chats.chats.value.any { it.id == id && it.busy } },
    )
    val accounts = AccountsRepository(link, agents, picker, clock, idFactory)
    val limits = ChatLimits(transcripts, chats, agents, accounts, scope, clock)
    val moves = AccountMoves(link, accounts, agents, chats, transcripts, actions, limits, scope, idFactory)
    runCurrent()
    return AccountHost(link, accounts, agents, chats, transcripts, actions, limits, moves)
}

const val NEW_AGENT = "agent-on-the-new-account"

/** A `list_agents` reply with one agent that owns [chats]. */
fun agentRow(id: String, chats: String, provider: AccountProvider): String {
    val owned = if (chats.isEmpty()) "" else chats.split(",").joinToString(",") { "\"$it\"" }
    return Fixtures.LIST_AGENTS.replace(Fixtures.AGENT, id).replace("fake-longrun", provider.configId).replace("\"ownsSession\":[]", "\"ownsSession\":[$owned]")
}
