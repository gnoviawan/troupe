package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlin.jvm.JvmInline

/** A chat (ACP session) id, e.g. `sess-b9ac9edb`. Encodes as a bare JSON string. */
@JvmInline
@Serializable
value class SessionId(val value: String) {
    override fun toString(): String = value
}

/** A live agent process id, minted by the host at `spawn_agent`. */
@JvmInline
@Serializable
value class AgentId(val value: String) {
    override fun toString(): String = value
}

/** A registered project id. */
@JvmInline
@Serializable
value class ProjectId(val value: String) {
    override fun toString(): String = value
}

/** A client-minted prompt turn id. On `send_prompt` it equals the request's `command_id`. */
@JvmInline
@Serializable
value class TurnId(val value: String) {
    override fun toString(): String = value
}

/**
 * Client-minted id of a mutating request: 1-128 characters of `[A-Za-z0-9_-]`
 * (`crates/troupe-protocol/src/version.rs`). A resend with the same id never runs twice.
 */
@JvmInline
@Serializable
value class CommandId(val value: String) {
    override fun toString(): String = value
}

/** A device id: server-assigned for a signed device, client-minted on the legacy token path. */
@JvmInline
@Serializable
value class DeviceId(val value: String) {
    override fun toString(): String = value
}
