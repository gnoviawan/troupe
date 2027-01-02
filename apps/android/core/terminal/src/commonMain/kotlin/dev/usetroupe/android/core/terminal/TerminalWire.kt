package dev.usetroupe.android.core.terminal

import dev.usetroupe.android.core.model.AuthChallenge
import dev.usetroupe.android.core.model.DeviceAuthenticatePayload
import dev.usetroupe.android.core.model.TroupeJson
import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put

/*
 * The `/terminal/ws` wire. Truth: `crates/troupe-protocol/src/terminal.rs` (types) and the host
 * handler `src-tauri/src/web/terminal_ws.rs` (+ `terminal_ws/commands.rs`); recorded frames in
 * `crates/troupe-protocol/fixtures/terminal-{request,reply,frame}.json`. Request and reply keys
 * are camelCase; lifecycle event payloads are snake_case (terminal.rs:1-3).
 */

/** A request `type` (terminal.rs:14-40 `WebTerminalRequestType`). */
enum class TerminalRequestType(val wire: String, val ledgered: Boolean = false) {
    Authenticate("authenticate"),
    Spawn("spawn", ledgered = true),
    Write("write", ledgered = true),
    Resize("resize"),
    Kill("kill", ledgered = true),
    Attach("attach"),
    Detach("detach"),
    ListPreserved("list_preserved"),
    SetVisibility("set_visibility"),
}

/** `spawn` payload (terminal.rs:279-305 `TerminalSpawnOptions`; `projectId` is required: commands.rs:58-70). */
@Serializable
data class SpawnPayload(
    val projectId: String,
    val cols: Int,
    val rows: Int,
    val cwd: String? = null,
    val shell: String? = null,
)

/** `attach` payload (terminal_ws.rs:964-974: `claim`, `lastSeq`, `logEpoch`). */
@Serializable
data class AttachPayload(val terminalId: String, val claim: String, val lastSeq: Long, val logEpoch: String? = null) {
    override fun toString(): String = "AttachPayload(terminalId=$terminalId, claim=<redacted>, lastSeq=$lastSeq, logEpoch=$logEpoch)"
}

/** `write` payload: text for the PTY (commands.rs:131-143; fixture `terminal-request.json` `write`). */
@Serializable
data class WritePayload(val terminalId: String, val data: String)

/** `resize` payload (terminal_ws.rs:942-962). */
@Serializable
data class ResizePayload(val terminalId: String, val cols: Int, val rows: Int)

/** `kill` and `detach` payload (commands.rs:201; terminal_ws.rs:1145-1150). */
@Serializable
data class TerminalIdPayload(val terminalId: String)

/** `list_preserved` payload: [terminalId] narrows the listing and its claim re-issue (terminal_ws.rs:1205-1226). */
@Serializable
data class ListPreservedPayload(val projectId: String, val terminalId: String? = null)

/** `set_visibility` payload (terminal_ws.rs:1152-1164). */
@Serializable
data class VisibilityPayload(val isVisible: Boolean)

/** `spawn` reply data (terminal.rs:307-320 `SpawnedTerminal`). */
@Serializable
data class SpawnedTerminal(
    val id: String,
    val shell: String,
    val cwd: String,
    val pid: Long,
    val cols: Int,
    val rows: Int,
    val claim: String,
) {
    override fun toString(): String = "SpawnedTerminal(id=$id, shell=$shell, cwd=$cwd, pid=$pid, cols=$cols, rows=$rows, claim=<redacted>)"
}

/** A terminal's last known state, sent on attach (terminal.rs:221-231 `TerminalStateSnapshot`). */
@Serializable
data class TerminalStateSnapshot(
    val cwd: String? = null,
    val gitBranch: String? = null,
    val exitCode: Int? = null,
    val exited: Boolean = false,
)

/** `attach` reply data (terminal.rs:322-337 `TerminalAttachResult`). It never carries a claim. */
@Serializable
data class TerminalAttachResult(
    val id: String,
    val shell: String,
    val cwd: String,
    val pid: Long,
    val cols: Int,
    val rows: Int,
    val latestSeq: Long,
    val gap: Boolean,
    val reset: Boolean,
    val logEpoch: String,
    val snapshot: TerminalStateSnapshot,
)

/**
 * One `list_preserved` terminal (`commands/terminal.rs:331` `list_preserved_reply`; fixture
 * `terminal-reply.json` `list_preserved`). [claim] is shared, not re-issued, when another
 * connection holds a live attachment, and null when no claim could be issued
 * (`pty/manager/lifecycle.rs:509-560`).
 */
@Serializable
data class PreservedTerminal(
    val id: String,
    val shell: String,
    val cwd: String,
    val pid: Long,
    val cols: Int,
    val rows: Int,
    val claim: String? = null,
    val hasLiveAttachment: Boolean = false,
) {
    override fun toString(): String =
        "PreservedTerminal(id=$id, shell=$shell, cwd=$cwd, pid=$pid, cols=$cols, rows=$rows, claim=${claim?.let { "<redacted>" }}, hasLiveAttachment=$hasLiveAttachment)"
}

@Serializable
data class PreservedTerminals(val projectId: String, val terminals: List<PreservedTerminal>)

/** A lifecycle event payload (terminal.rs:163-200 `WebTerminalEventPayload`), the ones the core reads. */
sealed interface TerminalEvent {
    val terminalId: String

    @Serializable
    data class Exit(
        @SerialName("terminal_id") override val terminalId: String,
        @SerialName("exit_code") val exitCode: Int? = null,
        val signal: Int? = null,
    ) : TerminalEvent

    @Serializable
    data class CwdChanged(@SerialName("terminal_id") override val terminalId: String, val cwd: String) : TerminalEvent

    @Serializable
    data class ExitCodeChanged(
        @SerialName("terminal_id") override val terminalId: String,
        @SerialName("exit_code") val exitCode: Int,
    ) : TerminalEvent

    /** `session_lifecycle`, `git_*_changed` and any later type: routed, not interpreted here. */
    data class Other(override val terminalId: String, val type: String) : TerminalEvent
}

/** Any frame the host writes on `/terminal/ws` (terminal.rs:205-216 `WebTerminalFrame`, plus `routes.changed`). */
sealed interface TerminalFrame {
    data class Challenge(val challenge: AuthChallenge) : TerminalFrame

    /** `{id, success: true, data}` (terminal.rs:85-91). */
    data class Ok(val id: String, val data: JsonElement) : TerminalFrame

    /** `{id, success: false, error, code}`: [error] is the message (terminal.rs:93-100). */
    data class Err(val id: String, val code: String, val error: String) : TerminalFrame

    /** One sequenced output chunk (terminal.rs:120-130). */
    class Data(val terminalId: String, val seq: Long, val bytes: ByteArray) : TerminalFrame

    /** The chunks after the attach cursor (terminal.rs:139-155; sent before the attach reply: terminal_ws.rs:1048-1061). */
    class Replay(
        val terminalId: String,
        val chunks: List<Chunk>,
        val gap: Boolean,
        val reset: Boolean,
        val logEpoch: String,
        val latestSeq: Long,
        val snapshot: TerminalStateSnapshot,
    ) : TerminalFrame

    class Chunk(val seq: Long, val bytes: ByteArray)

    /** The output stream lagged and lost chunks after [lastSeq] (terminal.rs:157-164; terminal_ws.rs:1111-1126). */
    data class Gap(val terminalId: String, val lastSeq: Long) : TerminalFrame

    data class Event(val event: TerminalEvent) : TerminalFrame

    /** A frame the core does not use (`routes.changed`: terminal.rs:349-354). */
    data object Ignored : TerminalFrame
}

object TerminalCodec {
    /**
     * A request frame (terminal.rs:63-79 `WebTerminalRequest`): `commandId` rides ledgered requests
     * (`spawn`, `write`, `kill`), which the host refuses without one (commands.rs:1-12).
     */
    fun request(id: String, type: TerminalRequestType, payload: JsonElement, commandId: String? = null): String =
        buildJsonObject {
            put("id", id)
            put("type", type.wire)
            put("payload", payload)
            if (commandId != null) put("commandId", commandId)
        }.toString()

    fun <T> payload(serializer: KSerializer<T>, value: T): JsonElement = TroupeJson.encodeToJsonElement(serializer, value)

    /**
     * The signed authenticate. Its `version` field is what makes the host take the device path
     * (terminal_ws.rs:749-752, 768-781).
     */
    fun authenticate(payload: DeviceAuthenticatePayload): JsonElement =
        TroupeJson.encodeToJsonElement(DeviceAuthenticatePayload.serializer(), payload)

    /** Decodes one host frame, or null for one it cannot read. */
    fun decode(text: String): TerminalFrame? = try {
        frame(TroupeJson.parseToJsonElement(text).jsonObject)
    } catch (_: IllegalArgumentException) {
        // SerializationException and the JsonPrimitive accessors' NumberFormatException are both one.
        null
    }

    private fun frame(obj: JsonObject): TerminalFrame {
        val id = obj.str("id")
        val success = (obj["success"] as? JsonPrimitive)?.booleanOrNull
        if (id != null && success != null) {
            return if (success) {
                TerminalFrame.Ok(id, obj["data"] ?: JsonNull)
            } else {
                TerminalFrame.Err(id, obj.str("code").orEmpty(), obj.str("error").orEmpty())
            }
        }
        return when (obj.str("type")) {
            "authChallenge" -> TerminalFrame.Challenge(
                TroupeJson.decodeFromJsonElement(AuthChallenge.serializer(), obj.required("payload")),
            )
            "data" -> TerminalFrame.Data(obj.requiredStr("terminalId"), obj.required("seq").jsonPrimitive.long, bytes(obj.required("data")))
            "replay" -> TerminalFrame.Replay(
                terminalId = obj.requiredStr("terminalId"),
                chunks = obj.required("chunks").jsonArray.map {
                    val chunk = it.jsonObject
                    TerminalFrame.Chunk(chunk.required("seq").jsonPrimitive.long, bytes(chunk.required("data")))
                },
                gap = obj.required("gap").jsonPrimitive.booleanOrNull ?: false,
                reset = obj.required("reset").jsonPrimitive.booleanOrNull ?: false,
                logEpoch = obj.requiredStr("logEpoch"),
                latestSeq = obj.required("latestSeq").jsonPrimitive.long,
                snapshot = TroupeJson.decodeFromJsonElement(TerminalStateSnapshot.serializer(), obj.required("snapshot")),
            )
            "gap" -> TerminalFrame.Gap(obj.requiredStr("terminalId"), obj.required("lastSeq").jsonPrimitive.long)
            "event" -> TerminalFrame.Event(event(obj.required("payload").jsonObject))
            else -> TerminalFrame.Ignored
        }
    }

    private fun event(payload: JsonObject): TerminalEvent = when (val type = payload.str("type")) {
        "exit" -> TroupeJson.decodeFromJsonElement(TerminalEvent.Exit.serializer(), payload)
        "cwd_changed" -> TroupeJson.decodeFromJsonElement(TerminalEvent.CwdChanged.serializer(), payload)
        "exit_code_changed" -> TroupeJson.decodeFromJsonElement(TerminalEvent.ExitCodeChanged.serializer(), payload)
        else -> TerminalEvent.Other(payload.requiredStr("terminal_id"), type.orEmpty())
    }

    /** `Vec<u8>` serializes as a JSON array of numbers (terminal.rs:129; terminal_ws.rs:1036). */
    private fun bytes(element: JsonElement): ByteArray {
        val array = element as? JsonArray ?: throw SerializationException("byte data is not an array")
        return ByteArray(array.size) { array[it].jsonPrimitive.int.toByte() }
    }

    private fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content

    private fun JsonObject.required(key: String): JsonElement = this[key] ?: throw SerializationException("missing $key")

    private fun JsonObject.requiredStr(key: String): String = str(key) ?: throw SerializationException("missing $key")
}
