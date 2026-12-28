package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SetConfigOptionPayload
import dev.usetroupe.android.core.model.SetModePayload
import dev.usetroupe.android.core.model.SetModelPayload
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.serialization.json.JsonPrimitive

/** What a chat runs on. */
data class Running(val model: String = "opus-5-5", val effort: String = "high", val mode: String = "default")

/**
 * A computer with one chat that rests. An agent that starts for it runs on [Running]'s defaults, takes
 * what it is told, and forgets it when it ends, as a real one does.
 */
class PicksHost(scope: CoroutineScope, spawn: String = Fixtures.SPAWN_REPLY_RESUME) {
    val chat = SessionId(Fixtures.CHAT)
    val agent = AgentId(Fixtures.AGENT)
    val link = FakeHostLink()

    /** What the agent runs on now. */
    var now = Running()

    /** What the agent offers besides the defaults. */
    var models = listOf("opus-5-5", "sonnet-5-5", "haiku-5-5")
    var modes = listOf("default", "plan", "acceptEdits")

    /** What the agent runs on when it starts, and says to a resume or a load. */
    var startsOn = Running()
    var saysNothing = false

    private var ids = 0
    val agents: AgentsRepository
    val picker: PickerRepository
    val actions: ChatActions

    val row = ChatSummary(
        id = chat,
        projectId = ProjectId("fixture-proj-a"),
        title = "Chat",
        createdAt = 1,
        updatedAt = 2,
        cwd = "/fixture/work/proj-a",
        status = PersistedSessionStatus.Active,
        stableAgentNamespace = "${CONFIG_NAMESPACE_PREFIX}fake-longrun",
    )
    val entry = ComposerAgentEntry(
        id = "fake-longrun",
        configId = "fake-longrun",
        name = "Fake Longrun",
        config = StoredAgentConfig(id = "fake-longrun", configId = "fake-longrun", name = "Fake Longrun", command = "fake-agent", args = listOf("--acp")),
        status = AgentStatus.Ready,
    )

    init {
        rests()
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(spawn))
        listOf(WsRequestType.ResumeSession, WsRequestType.LoadSession).forEach { type -> link.on(type) { WsResult.Ok(opens()) } }
        link.on(WsRequestType.SetModel) {
            now = now.copy(model = (it as SetModelPayload).modelId)
            WsResult.Ok(Empty)
        }
        link.on(WsRequestType.SetMode) {
            now = now.copy(mode = (it as SetModePayload).modeId)
            WsResult.Ok(Empty)
        }
        link.on(WsRequestType.SetConfigOption) {
            now = now.copy(effort = (it as SetConfigOptionPayload).valueId.content)
            WsResult.Ok(options(now))
        }
        agents = AgentsRepository(link, scope)
        picker = PickerRepository(link, scope)
        actions = ChatActions(link, agents, picker, scope, idFactory = { "id-${ids++}" })
    }

    private fun opens(): SessionReopenOutcome {
        now = startsOn
        runs()
        return if (saysNothing) SessionReopenOutcome() else SessionReopenOutcome(modes = modes(now), configOptions = options(now))
    }

    /** No agent has the chat. */
    fun rests() = link.respond(WsRequestType.ListAgents, emptyList<WsAgentSummary>())

    /** The agent has it. */
    fun runs() = link.respond(
        WsRequestType.ListAgents,
        Fixtures.agents(Fixtures.LIST_AGENTS.replace("\"ownsSession\":[]", "\"ownsSession\":[\"${Fixtures.CHAT}\"]")),
    )

    fun options(on: Running): List<SessionConfigOption> = Fixtures.configOptions(
        """[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"${on.model}","options":[${models.joinToString(",") { """{"value":"$it","name":"$it"}""" }}]},""" +
            """{"id":"thought_level","name":"Thinking","category":"thought_level","type":"select","currentValue":"${on.effort}","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]""",
    )

    fun modes(on: Running): SessionModeState = TroupeJson.decodeFromJsonElement(
        SessionModeState.serializer(),
        Fixtures.json("""{"currentModeId":"${on.mode}","availableModes":[${modes.joinToString(",") { """{"id":"$it","name":"$it"}""" }}]}"""),
    )

    /** The chat ran on [on] when its agent stopped, and this phone saw that. */
    fun showed(on: Running) = picker.seed(chat, agent, modes = modes(on), configOptions = options(on))

    fun page(on: Running, seq: Long): MaterializedSessionPayload =
        Fixtures.history(Fixtures.HISTORY_TAIL).copy(configOptions = options(on), modes = modes(on), controlsSeq = seq)

    /** The computer says the chat ran on [on]. */
    fun recorded(on: Running, seq: Long = 60) = link.respond(WsRequestType.GetSessionPayloadTail, page(on, seq))

    /** What the chips show. */
    val shown: Running
        get() = picker.controlsFor(chat).value.let {
            Running(it.currentModelId.orEmpty(), (it.thoughtLevelOption?.currentValue as? JsonPrimitive)?.content.orEmpty(), it.currentModeId.orEmpty())
        }

    /** What the agent was told, in order. */
    val told: List<String>
        get() = link.calls.mapNotNull {
            when (val sent = it.payload) {
                is SetModelPayload -> "model ${sent.modelId}"
                is SetModePayload -> "mode ${sent.modeId}"
                is SetConfigOptionPayload -> "${sent.configId} ${sent.valueId.content}"
                is SendPromptPayload -> "say ${sent.text}"
                else -> null
            }
        }

    /** What the app does with a typed message when it sees no agent that is ready: it opens the chat, then sends. */
    suspend fun type(text: String): ReopenResult = actions.openChat(row, entry).also { opened ->
        val ready = when (opened) {
            is ReopenResult.AlreadyLive -> opened.agentId
            is ReopenResult.Reopened -> opened.agentId
            else -> return@also
        }
        actions.submit(chat, ready, text, turnId = TurnId("turn-${ids++}"))
    }
}
