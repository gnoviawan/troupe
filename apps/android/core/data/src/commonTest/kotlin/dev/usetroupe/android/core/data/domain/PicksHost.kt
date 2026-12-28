package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SendPromptPayload
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SessionModel
import dev.usetroupe.android.core.model.SessionModelState
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SessionSnapshot
import dev.usetroupe.android.core.model.SetConfigOptionPayload
import dev.usetroupe.android.core.model.SetModePayload
import dev.usetroupe.android.core.model.SetModelPayload
import dev.usetroupe.android.core.model.SteerPromptPayload
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.coroutines.EmptyCoroutineContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.serialization.json.JsonPrimitive

/** Whether the host's event about a mode comes to this phone, and when. */
enum class Says { BeforeTheReply, Never }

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

    /** The efforts a model has; every one that is not here has all three. */
    var efforts = mapOf<String, List<String>>()

    /** What the agent runs on when it starts, and says to a resume or a load. */
    var startsOn = Running()
    var saysNothing = false

    /** The agent takes a mode and stays in its own. */
    var staysInItsMode = false

    /** When the phone hears of a change by an event. The log of the host has it before the reply. */
    var says = Says.BeforeTheReply

    /** Whether the host answers when the phone asks for a page. */
    var sendsPages = true

    /** What the host's log says the chat runs on, and where the last change of it is. */
    private var logged: Running? = null
    private var seq = 0L

    private var ids = 0
    val domain: HostDomain
    val agents: AgentsRepository get() = domain.agents
    val picker: PickerRepository get() = domain.picker
    val actions: ChatActions get() = domain.actions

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
            val model = (it as SetModelPayload).modelId
            now = now.copy(model = model, effort = now.effort.takeIf { effort -> effort in effortsOf(model) } ?: effortsOf(model).last())
            log((logged ?: now).copy(model = now.model, effort = now.effort), SessionEvent.ConfigOptionsUpdated(agent, chat, options(now)))
            WsResult.Ok(Empty)
        }
        link.on(WsRequestType.SetMode) {
            if (!staysInItsMode) now = now.copy(mode = (it as SetModePayload).modeId)
            log((logged ?: now).copy(mode = now.mode), SessionEvent.ModeUpdated(agent, chat, now.mode))
            WsResult.Ok(Empty)
        }
        link.on(WsRequestType.SetConfigOption) {
            now = now.copy(effort = (it as SetConfigOptionPayload).valueId.content)
            log((logged ?: now).copy(model = now.model, effort = now.effort), SessionEvent.ConfigOptionsUpdated(agent, chat, options(now)))
            WsResult.Ok(options(now))
        }
        link.on(WsRequestType.GetSessionPayloadTail) {
            logged?.takeIf { sendsPages }?.let { WsResult.Ok(page(it, seq)) } ?: WsResult.Failed(RequestFailure.NotConnected)
        }
        domain = HostDomain(link, scope, "host-fixture", idFactory = { "id-${ids++}" }, compute = EmptyCoroutineContext)
    }

    private fun log(on: Running, event: SessionEvent) {
        logged = on
        seq++
        if (says == Says.BeforeTheReply) picker.apply(event, seq)
    }

    private fun effortsOf(model: String) = efforts[model] ?: listOf("low", "medium", "high")

    private fun opens(): SessionReopenOutcome {
        now = startsOn
        runs()
        return if (saysNothing) SessionReopenOutcome() else SessionReopenOutcome(modes = modes(now), models = models(now), configOptions = options(now))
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
            """{"id":"thought_level","name":"Thinking","category":"thought_level","type":"select","currentValue":"${on.effort}","options":[${effortsOf(on.model).joinToString(",") { """{"value":"$it","name":"$it"}""" }}]}]""",
    )

    /** The real host sends these along with the model option, and builds them from it. */
    fun models(on: Running) = SessionModelState(on.model, models.map { SessionModel(it, it) })

    fun modes(on: Running): SessionModeState = TroupeJson.decodeFromJsonElement(
        SessionModeState.serializer(),
        Fixtures.json("""{"currentModeId":"${on.mode}","availableModes":[${modes.joinToString(",") { """{"id":"$it","name":"$it"}""" }}]}"""),
    )

    /** The chat ran on [on] when its agent stopped, and this phone saw that. */
    fun showed(on: Running) {
        recorded(on)
        picker.seedFromHistory(chat, agent, page(on, seq))
    }

    fun page(on: Running, seq: Long): MaterializedSessionPayload =
        Fixtures.history(Fixtures.HISTORY_TAIL).copy(configOptions = options(on), modes = modes(on), models = models(on), controlsSeq = seq)

    /** The chat came to run on [on], and this phone did not hear of it. */
    fun recorded(on: Running) {
        logged = on
        seq += 50
    }

    /** The phone reads a page of the chat, as it does when it opens it. */
    fun phoneReadsAPage() = picker.seedFromHistory(chat, agent, page(checkNotNull(logged), seq))

    /**
     * The host starts its log over and the phone hears of it, with [events] as the end of the new log.
     * The chat came to run on [on] at [CHANGED_AT], a lower number than any of the old log.
     */
    suspend fun startsItsLogOver(on: Running, vararg events: WsEvent) {
        logged = on
        seq = CHANGED_AT
        val last = events.maxOf { it.seq }
        link.stream(chat.value).push(
            SessionUpdate.Reset(SessionSnapshot(chat, watermark = last, headSeq = last, logEpoch = "epoch-2", events = events.toList()), events.map { it.decode() }),
        )
    }

    /** What the new log has at [CHANGED_AT]. */
    fun changed(event: SessionEvent): WsEvent = SessionEvents.envelope(chat, CHANGED_AT, event)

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
                is SteerPromptPayload -> "steer ${sent.text}"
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

    private companion object {
        const val CHANGED_AT = 4L
    }
}
