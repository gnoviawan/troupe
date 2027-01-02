package dev.usetroupe.android.terminal

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import dev.usetroupe.android.core.data.session.TroupeDataStores
import kotlinx.coroutines.flow.first
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** A command typed on this phone, for Command history and New terminal's Recent chips. */
data class HistoryEntry(val command: String, val terminalName: String, val atMs: Long)

/** One terminal inside a snapshot: what a restore spawns again and the output it draws above it. */
data class SavedTerminal(val name: String, val cwd: String?, val output: List<String>)

data class Snapshot(val id: String, val name: String, val createdAtMs: Long, val terminals: List<SavedTerminal>)

/**
 * What this phone keeps about one project's terminals. The host has no field for any of it: a
 * terminal's name, the commands typed and snapshots are this device's, as they are for the web
 * app (device-scoped there too, `persistence.types.ts` `KEY_SCOPES`).
 */
data class ProjectNotes(
    /** Terminal id to the name this phone gave it. */
    val names: Map<String, String> = emptyMap(),
    /** Newest first, at most [MAX_HISTORY]. */
    val history: List<HistoryEntry> = emptyList(),
    /** Newest first. */
    val snapshots: List<Snapshot> = emptyList(),
) {
    companion object {
        const val MAX_HISTORY = 500
        const val SNAPSHOT_LINES = 1_000
    }
}

/** Reads and writes [ProjectNotes]; a seam so ViewModel tests keep them in memory. */
interface TerminalNotes {
    suspend fun load(hostId: String, projectId: String): ProjectNotes

    suspend fun save(hostId: String, projectId: String, notes: ProjectNotes)

    suspend fun fontSize(): Int?

    suspend fun saveFontSize(size: Int)
}

class InMemoryTerminalNotes : TerminalNotes {
    private val notes = HashMap<String, ProjectNotes>()
    private var font: Int? = null

    override suspend fun load(hostId: String, projectId: String): ProjectNotes = notes["$hostId/$projectId"] ?: ProjectNotes()

    override suspend fun save(hostId: String, projectId: String, notes: ProjectNotes) {
        this.notes["$hostId/$projectId"] = notes
    }

    override suspend fun fontSize(): Int? = font

    override suspend fun saveFontSize(size: Int) {
        font = size
    }
}

/** [TerminalNotes] in `files/datastore/terminal_notes.preferences_pb`, one JSON value per project. */
class DataStoreTerminalNotes(private val dataStore: DataStore<Preferences>) : TerminalNotes {
    override suspend fun load(hostId: String, projectId: String): ProjectNotes =
        dataStore.data.first()[key(hostId, projectId)]?.let(NotesCodec::decode) ?: ProjectNotes()

    override suspend fun save(hostId: String, projectId: String, notes: ProjectNotes) {
        dataStore.edit { it[key(hostId, projectId)] = NotesCodec.encode(notes) }
    }

    override suspend fun fontSize(): Int? = dataStore.data.first()[FONT_SIZE]

    override suspend fun saveFontSize(size: Int) {
        dataStore.edit { it[FONT_SIZE] = size }
    }

    private fun key(hostId: String, projectId: String) = stringPreferencesKey("project:$hostId:$projectId")

    companion object {
        private val FONT_SIZE = intPreferencesKey("font_size")

        fun create(context: Context): DataStoreTerminalNotes =
            DataStoreTerminalNotes(TroupeDataStores.preferences(context, "terminal_notes"))
    }
}

/** [ProjectNotes] to JSON and back. A value that does not decode reads as empty notes. */
internal object NotesCodec {
    fun encode(notes: ProjectNotes): String = buildJsonObject {
        put("names", JsonObject(notes.names.mapValues { JsonPrimitive(it.value) }))
        put(
            "history",
            buildJsonArray {
                notes.history.forEach { h ->
                    add(buildJsonObject {
                        put("command", h.command)
                        put("terminalName", h.terminalName)
                        put("at", h.atMs)
                    })
                }
            },
        )
        put(
            "snapshots",
            buildJsonArray {
                notes.snapshots.forEach { s ->
                    add(buildJsonObject {
                        put("id", s.id)
                        put("name", s.name)
                        put("createdAt", s.createdAtMs)
                        put(
                            "terminals",
                            buildJsonArray {
                                s.terminals.forEach { t ->
                                    add(buildJsonObject {
                                        put("name", t.name)
                                        t.cwd?.let { put("cwd", it) }
                                        put("output", JsonArray(t.output.map(::JsonPrimitive)))
                                    })
                                }
                            },
                        )
                    })
                }
            },
        )
    }.toString()

    fun decode(text: String): ProjectNotes = runCatching {
        val root = Json.parseToJsonElement(text).jsonObject
        ProjectNotes(
            names = root["names"]?.jsonObject?.mapValues { it.value.jsonPrimitive.content } ?: emptyMap(),
            history = root["history"]?.jsonArray?.map { e ->
                val o = e.jsonObject
                HistoryEntry(o.string("command"), o.string("terminalName"), o["at"]?.jsonPrimitive?.longOrNull ?: 0L)
            } ?: emptyList(),
            snapshots = root["snapshots"]?.jsonArray?.map { e ->
                val o = e.jsonObject
                Snapshot(
                    id = o.string("id"),
                    name = o.string("name"),
                    createdAtMs = o["createdAt"]?.jsonPrimitive?.longOrNull ?: 0L,
                    terminals = o["terminals"]?.jsonArray?.map { t ->
                        val to = t.jsonObject
                        SavedTerminal(
                            name = to.string("name"),
                            cwd = to["cwd"]?.jsonPrimitive?.contentOrNull,
                            output = to["output"]?.jsonArray?.map { it.jsonPrimitive.content } ?: emptyList(),
                        )
                    } ?: emptyList(),
                )
            } ?: emptyList(),
        )
    }.getOrDefault(ProjectNotes())

    private fun JsonObject.string(name: String): String = this[name]?.jsonPrimitive?.contentOrNull.orEmpty()
}
