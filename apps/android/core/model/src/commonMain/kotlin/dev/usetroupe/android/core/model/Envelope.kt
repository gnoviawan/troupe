package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

// `/ws` frame envelopes (`crates/troupe-protocol/src/ws/frames.rs`, `watch.rs`). Envelope
// keys are snake_case (`command_id`, `visible_at`); payloads stay raw JsonElement here and
// are typed by [WsMethod] (replies), [SessionEvents] (events) and [WatchUpdates] (watches).
//
// A body can hold a credential, the connector list with its keys or a pasted install source. So no
// `toString` in this file prints one, nor do the untyped updates it can decode to.

/**
 * A request frame, client to host (`frames.rs` `WsRequest`). [payload] defaults to
 * `null` on the host when absent. [commandId] is required on ledgered mutating requests.
 */
data class WsRequest(
    val id: String,
    val type: WsRequestType,
    val payload: JsonElement = JsonNull,
    val commandId: CommandId? = null,
) {
    override fun toString(): String = "WsRequest($id, $type, commandId=$commandId)"
}

/** Any frame the host writes on `/ws` (`frames.rs` `WsServerFrame`). */
sealed interface WsServerFrame

/** A reply to the request with the same [id], untagged on `ok` (`frames.rs` `WsReply`). */
sealed interface WsReply : WsServerFrame {
    val id: String

    /** The session log seq the effect is visible at, on session commands (`visible_at`). */
    val visibleAt: Long?

    /**
     * `ok: true`. [payload] is `null` when the key is absent and [JsonNull] when the host
     * wrote `"payload": null`; it can be any JSON value (`send_prompt` answers a string).
     */
    data class Ok(
        override val id: String,
        val payload: JsonElement? = null,
        override val visibleAt: Long? = null,
    ) : WsReply {
        override fun toString(): String = "Ok($id, visibleAt=$visibleAt)"
    }

    /** `ok: false`. */
    data class Err(
        override val id: String,
        val error: WsError,
        override val visibleAt: Long? = null,
    ) : WsReply
}

/** The `err` object of a failed reply (`frames.rs` `WsError`). */
@Serializable
data class WsError(
    val code: WsErrorCode,
    val message: String,
    /** Set on `project_busy`: the live entities bound to the project. */
    val details: ProjectBusyDetails? = null,
)

/** `err.details` of a `project_busy` refusal (`payloads.rs` `ProjectBusyDetails`). */
@Serializable
data class ProjectBusyDetails(val sessions: List<String>, val terminals: List<String>)

/**
 * A session log or host control event (`frames.rs` `WsEvent`). [sid] is `null` and [seq]
 * is `0` for agent- and relay-level events; those are not cursor events.
 * Type the payload with [SessionEvents.decode].
 */
@Serializable(with = WsEventSerializer::class)
data class WsEvent(
    val sid: SessionId?,
    val seq: Long,
    val type: WsEventType,
    val payload: JsonElement,
) : WsServerFrame {
    /** The typed payload; an unmodelled `type` decodes to [SessionEvent.Unknown]. */
    fun decode(): SessionEvent = SessionEvents.decode(type, payload)

    override fun toString(): String = "WsEvent(sid=$sid, seq=$seq, $type)"
}

/** Several events queued together (`frames.rs` `WsEventBatchFrame`). Process them in order. */
data class WsEventBatch(val events: List<WsEvent>) : WsServerFrame

/** Lossy events of [sid] were dropped for this connection; recover the session (`frames.rs` `WsGapFrame`). */
data class WsGap(val sid: SessionId) : WsServerFrame

/** The host is alive; written every 10 s (`frames.rs` `WsHeartbeatFrame`). */
data object WsHeartbeat : WsServerFrame

/** `canvas_call` / `canvas_lease_lost`: desktop canvas control, ignored by a v1 client. */
data class WsCanvasFrame(val type: String, val raw: JsonObject) : WsServerFrame {
    override fun toString(): String = "WsCanvasFrame($type)"
}

/** A frame that matches no envelope: kept so a malformed or future frame never fails the socket. */
data class WsUnrecognizedFrame(val raw: JsonElement) : WsServerFrame {
    override fun toString(): String = "WsUnrecognizedFrame(keys=${(raw as? JsonObject)?.keys})"
}

/** `(hostEpoch, n)`: `n` is 1 for the state frame and rises by one per frame (`watch.rs` `WsWatchRevision`). */
@Serializable
data class WatchRevision(val hostEpoch: String, val n: Long)

/** A watch frame: exactly one of the full state and a delta (`watch.rs` `WsWatchFrame`). */
sealed interface WsWatchFrame : WsServerFrame {
    val watch: WsWatchName
    val scope: String
    val revision: WatchRevision

    /** The typed body; an unmodelled watch decodes to [WatchUpdate.Unknown]. */
    fun decode(): WatchUpdate = WatchUpdates.decode(this)

    /** The full state; written with `reset: true`. */
    data class State(
        override val watch: WsWatchName,
        override val scope: String,
        override val revision: WatchRevision,
        val state: JsonElement,
    ) : WsWatchFrame {
        override fun toString(): String = "State($watch, scope=$scope, $revision)"
    }

    /** One change after the state. */
    data class Delta(
        override val watch: WsWatchName,
        override val scope: String,
        override val revision: WatchRevision,
        val delta: JsonElement,
    ) : WsWatchFrame {
        override fun toString(): String = "Delta($watch, scope=$scope, $revision)"
    }
}

/** Id-less lifecycle control frames: no reply, ignored before auth (`ws/relay/mod.rs`). */
enum class WsLifecycleSignal(val wire: String) {
    /** Raises the host's idle ceiling to 300 s. Any later frame drops it back, so re-send after each request. */
    Background("background"),

    /** Drops the idle ceiling back to 75 s. */
    Foreground("foreground"),
}

/** Reads and writes `/ws` envelopes. */
object WsCodec {
    /** Decodes one text frame. Throws [SerializationException] only when [text] is not JSON. */
    fun decodeServerFrame(text: String): WsServerFrame =
        decodeServerFrame(TroupeJson.parseToJsonElement(text))

    /**
     * Decodes one host frame in the host's untagged order: reply, `events`, `gap`,
     * `heartbeat`, `watch`, canvas, else a session event. Never throws.
     */
    fun decodeServerFrame(element: JsonElement): WsServerFrame {
        val obj = element as? JsonObject ?: return WsUnrecognizedFrame(element)
        decodeReply(obj)?.let { return it }
        when (obj.string("type")) {
            "events" -> (obj["events"] as? JsonArray)?.let { events ->
                val decoded = events.map { (it as? JsonObject)?.let(::decodeEvent) }
                return if (decoded.all { it != null }) {
                    WsEventBatch(decoded.filterNotNull())
                } else {
                    WsUnrecognizedFrame(element)
                }
            }
            "gap" -> obj.string("sid")?.let { return WsGap(SessionId(it)) }
            "heartbeat" -> return WsHeartbeat
            "watch" -> if ("id" !in obj) decodeWatch(obj)?.let { return it }
            "canvas_call", "canvas_lease_lost" -> return WsCanvasFrame(obj.string("type")!!, obj)
        }
        return decodeEvent(obj) ?: WsUnrecognizedFrame(element)
    }

    fun encodeServerFrame(frame: WsServerFrame): JsonElement = when (frame) {
        is WsReply.Ok -> buildJsonObject {
            put("id", frame.id)
            put("ok", true)
            frame.payload?.let { put("payload", it) }
            frame.visibleAt?.let { put("visible_at", it) }
        }
        is WsReply.Err -> buildJsonObject {
            put("id", frame.id)
            put("ok", false)
            put("err", TroupeJson.encodeToJsonElement(WsError.serializer(), frame.error))
            frame.visibleAt?.let { put("visible_at", it) }
        }
        is WsEvent -> encodeEvent(frame)
        is WsEventBatch -> buildJsonObject {
            put("type", "events")
            put("events", JsonArray(frame.events.map(::encodeEvent)))
        }
        is WsGap -> buildJsonObject {
            put("type", "gap")
            put("sid", frame.sid.value)
        }
        WsHeartbeat -> buildJsonObject { put("type", "heartbeat") }
        is WsWatchFrame -> encodeWatch(frame)
        is WsCanvasFrame -> frame.raw
        is WsUnrecognizedFrame -> frame.raw
    }

    fun encodeRequest(request: WsRequest): JsonObject = buildJsonObject {
        put("id", request.id)
        put("type", request.type.value)
        put("payload", request.payload)
        request.commandId?.let { put("command_id", it.value) }
    }

    fun encodeRequestText(request: WsRequest): String = encodeRequest(request).toString()

    /** Decodes a request frame (fakes and tests). Throws [SerializationException] when malformed. */
    fun decodeRequest(element: JsonElement): WsRequest {
        val obj = element.asObject("request frame")
        return WsRequest(
            id = obj.string("id") ?: throw SerializationException("request frame has no id"),
            type = WsRequestType(obj.string("type") ?: throw SerializationException("request frame has no type")),
            payload = obj["payload"] ?: JsonNull,
            commandId = obj.string("command_id")?.let(::CommandId),
        )
    }

    fun lifecycleFrame(signal: WsLifecycleSignal): String =
        buildJsonObject { put("type", signal.wire) }.toString()

    private fun decodeReply(obj: JsonObject): WsReply? {
        val id = obj.string("id") ?: return null
        val ok = (obj["ok"] as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull ?: return null
        val visibleAt = (obj["visible_at"] as? JsonPrimitive)?.takeIf { !it.isString }?.longOrNull
        if (ok) return WsReply.Ok(id, obj["payload"], visibleAt)
        val err = obj["err"] as? JsonObject ?: return null
        val error = runCatching { TroupeJson.decodeFromJsonElement(WsError.serializer(), err) }.getOrNull()
            ?: return null
        return WsReply.Err(id, error, visibleAt)
    }

    internal fun decodeEvent(obj: JsonObject): WsEvent? {
        val type = obj.string("type") ?: return null
        val seq = (obj["seq"] as? JsonPrimitive)?.takeIf { !it.isString }?.longOrNull ?: return null
        val sid = when (val raw = obj["sid"]) {
            null, JsonNull -> null
            is JsonPrimitive -> if (raw.isString) SessionId(raw.content) else return null
            else -> return null
        }
        return WsEvent(sid, seq, WsEventType(type), obj["payload"] ?: JsonNull)
    }

    internal fun encodeEvent(event: WsEvent): JsonObject = buildJsonObject {
        put("sid", event.sid?.value)
        put("seq", event.seq)
        put("type", event.type.value)
        put("payload", event.payload)
    }

    private fun decodeWatch(obj: JsonObject): WsWatchFrame? {
        val watch = obj.string("watch")?.let(::WsWatchName) ?: return null
        val scope = obj.string("scope") ?: return null
        val revision = (obj["revision"] as? JsonObject)?.let {
            runCatching { TroupeJson.decodeFromJsonElement(WatchRevision.serializer(), it) }.getOrNull()
        } ?: return null
        obj["state"]?.let { return WsWatchFrame.State(watch, scope, revision, it) }
        obj["delta"]?.let { return WsWatchFrame.Delta(watch, scope, revision, it) }
        return null
    }

    private fun encodeWatch(frame: WsWatchFrame): JsonObject = buildJsonObject {
        put("type", "watch")
        put("watch", frame.watch.value)
        put("scope", frame.scope)
        put("revision", TroupeJson.encodeToJsonElement(WatchRevision.serializer(), frame.revision))
        when (frame) {
            is WsWatchFrame.State -> {
                put("reset", true)
                put("state", frame.state)
            }
            is WsWatchFrame.Delta -> put("delta", frame.delta)
        }
    }
}

/** [WsEvent] inside a typed payload (`recover_session_snapshot` `events`). */
internal object WsEventSerializer : JsonTreeSerializer<WsEvent>("dev.usetroupe.android.core.model.WsEvent") {
    override fun fromJson(element: JsonElement, json: Json): WsEvent =
        WsCodec.decodeEvent(element.asObject("event")) ?: throw SerializationException("malformed event")

    override fun toJson(value: WsEvent, json: Json): JsonElement = WsCodec.encodeEvent(value)
}
