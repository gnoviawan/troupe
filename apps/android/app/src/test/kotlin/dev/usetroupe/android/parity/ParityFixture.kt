package dev.usetroupe.android.parity

import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.StoredAgentConfig
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long

/**
 * `tools/parity-android/fixture.json`, the world the PWA parity capture draws too, read into the
 * app's fakes. Chat transcripts are `/ws` events folded by the real [TranscriptFold], so both
 * clients render the same log.
 */
class ParityFixture private constructor(private val root: JsonObject) {
    val now: Long = root.long("now")
    val activeHostId: String = root.string("activeHostId")

    val hosts: List<SavedHost> = root.array("hosts").map { host ->
        Fixtures.host(host.string("id"), host.string("name"), relay = host.string("route") == "relay")
            .copy(lastSeenAt = now - host.long("lastSeenAgoMs"))
    }

    val projects = ProjectsState(
        projects = root.array("projects").map { p ->
            Project(ProjectId(p.string("id")), p.string("name"), color = p.string("color"), path = p.string("path"))
        },
        activeProjectId = ProjectId(root.string("activeProjectId")),
        loaded = true,
    )

    val agents: List<ComposerAgentEntry> = root.array("agents").map { agent ->
        val command = agent["command"]?.jsonPrimitive?.contentOrNull
        val ready = agent.string("status") == "ready"
        ComposerAgentEntry(
            id = agent.string("id"),
            configId = agent.string("configId"),
            name = agent.string("name"),
            config = command?.let { StoredAgentConfig(id = agent.string("configId"), name = agent.string("name"), command = it) },
            status = if (ready) AgentStatus.Ready else AgentStatus.InstallRequired,
            installable = !ready,
            stored = command != null,
        )
    }

    private val runtimeAgent = root.getValue("runtimeAgent").jsonObject

    val chats: List<ChatSummary> = root.array("chats").map { chat ->
        val projectId = chat["projectId"]?.jsonPrimitive?.contentOrNull
        val age = chat.long("ageMs")
        ChatSummary(
            id = SessionId(chat.string("id")),
            projectId = projectId?.let(::ProjectId),
            title = chat.string("title"),
            createdAt = now - age - 1_000,
            updatedAt = now - age,
            cwd = projects.projects.firstOrNull { it.id.value == projectId }?.path ?: "/src",
            status = PersistedSessionStatus.Active,
            busy = chat.bool("busy"),
            unread = chat.bool("unread"),
            quick = projectId == null,
            stableAgentNamespace = "config:${runtimeAgent.string("configId")}",
        )
    }

    /** Each chat's events folded from an empty model, as a live chat replays its log. */
    val transcripts: Map<String, TranscriptModel> = root.getValue("transcripts").jsonObject.mapValues { (chatId, events) ->
        val start = TranscriptModel(
            chatId = SessionId(chatId),
            agentId = AgentId(runtimeAgent.string("id")),
            title = chats.firstOrNull { it.id.value == chatId }?.title,
        )
        val folded = TranscriptFold.applyAll(
            start,
            events.jsonArray.map { event ->
                val e = event.jsonObject
                e.long("seq") to SessionEvents.decode(WsEventType(e.string("type")), e.getValue("payload"))
            },
        )
        folded.copy(hasOlder = false)
    }

    /** A connected host's workspace holding the fixture's projects, chats, agents and live transcripts. */
    fun workspace(): FakeWorkspace = FakeWorkspace(
        hostId = activeHostId,
        projects = projects,
        chats = chats,
        entries = agents,
    ).apply {
        transcripts.forEach { (chatId, model) ->
            live(chatId, agent = model.agentId?.value ?: "agent-1")
            transcript(chatId, model)
        }
    }

    companion object {
        const val PATH = "tools/parity-android/fixture.json"

        /** Finds the fixture by walking up from the test's working directory (the module dir under Gradle). */
        fun load(): ParityFixture {
            var dir: File? = File(System.getProperty("user.dir")).absoluteFile
            while (dir != null) {
                val file = File(dir, PATH)
                if (file.isFile) return ParityFixture(Json.parseToJsonElement(file.readText()).jsonObject)
                dir = dir.parentFile
            }
            error("$PATH not found above ${System.getProperty("user.dir")}")
        }
    }
}

private fun JsonObject.string(key: String): String = getValue(key).jsonPrimitive.contentOrNull ?: error("$key is null")

private fun JsonObject.long(key: String): Long = getValue(key).jsonPrimitive.long

private fun JsonObject.bool(key: String): Boolean = getValue(key).jsonPrimitive.boolean

private fun JsonObject.array(key: String): List<JsonObject> = getValue(key).jsonArray.map { it.jsonObject }
