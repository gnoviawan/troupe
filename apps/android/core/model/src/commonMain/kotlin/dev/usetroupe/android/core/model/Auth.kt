@file:OptIn(ExperimentalSerializationApi::class)

package dev.usetroupe.android.core.model

import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.Serializable

// `authenticate` shapes (`crates/troupe-protocol/src/ws/payloads.rs`). The signature
// transcript, DER-to-P1363 conversion and E2EE live in :core:net; this file only models
// what travels on the wire. Secrets never appear in toString().

private const val REDACTED = "<redacted>"

/**
 * Legacy token `authenticate` payload (`payloads.rs` `AcpAuthenticatePayload`). A migration
 * aid; a native client signs in with [DeviceAuthenticatePayload].
 */
@Serializable
data class AcpAuthenticatePayload(
    val token: String? = null,
    val protocolVersion: Int,
    val deviceId: DeviceId,
    val clientInstanceId: String,
    val hostLocalToken: String? = null,
) {
    override fun toString(): String =
        "AcpAuthenticatePayload(token=${token?.let { REDACTED }}, protocolVersion=$protocolVersion, " +
            "deviceId=$deviceId, clientInstanceId=$clientInstanceId, hostLocalToken=${hostLocalToken?.let { REDACTED }})"
}

/** Legacy token `authenticate` reply (`payloads.rs` `AcpAuthenticateReply`). */
@Serializable
data class AcpAuthenticateReply(
    val historyMode: HistoryMode? = null,
    val runtimePolicy: AcpRuntimePolicy? = null,
    val protocolVersion: Int? = null,
    val credential: String? = null,
) {
    override fun toString(): String =
        "AcpAuthenticateReply(historyMode=$historyMode, runtimePolicy=$runtimePolicy, " +
            "protocolVersion=$protocolVersion, credential=${credential?.let { REDACTED }})"
}

/**
 * Turn and keepalive budgets handed out at `authenticate`, in ms (`payloads.rs`
 * `AcpRuntimePolicy`). `0` means no limit for the two turn budgets.
 */
@Serializable
data class AcpRuntimePolicy(
    val turnTimeoutMs: Long,
    val promptInactivityTimeoutMs: Long,
    val pingIntervalMs: Long,
    val pongTimeoutMs: Long,
)

/**
 * The challenge a remote-auth host sends right after `auth_required`
 * (`payloads.rs` `AuthChallenge`; event type `authChallenge`). The nonce lives 30 s and is single-use.
 */
@Serializable
data class AuthChallenge(
    val version: Int,
    val hostId: String,
    val publicSpki: String,
    val nonce: String,
    val expiresAt: Long,
    val carrier: String,
)

/**
 * Signed v2 device `authenticate` payload (`payloads.rs` `DeviceAuthenticatePayload`).
 * Exactly one secret field ([credential], [pairingCode], [token] or [connectGrant]) is set.
 * [signature] is base64url of the 64-byte P1363 `r||s` over the transcript.
 */
@Serializable
data class DeviceAuthenticatePayload(
    @EncodeDefault val protocolVersion: Int = WS_PROTOCOL_VERSION,
    @EncodeDefault val version: Int = DEVICE_AUTH_VERSION,
    val clientInstanceId: String,
    val deviceId: DeviceId? = null,
    val credential: String? = null,
    val publicSpki: String? = null,
    val signature: String? = null,
    val pairingCode: String? = null,
    val connectGrant: String? = null,
    val token: String? = null,
    val name: String? = null,
    val platform: String? = null,
    val cursor: Long? = null,
) {
    override fun toString(): String =
        "DeviceAuthenticatePayload(protocolVersion=$protocolVersion, version=$version, " +
            "clientInstanceId=$clientInstanceId, deviceId=$deviceId, credential=${credential?.let { REDACTED }}, " +
            "publicSpki=$publicSpki, signature=$signature, pairingCode=${pairingCode?.let { REDACTED }}, " +
            "connectGrant=${connectGrant?.let { REDACTED }}, token=${token?.let { REDACTED }}, name=$name, " +
            "platform=$platform, cursor=$cursor)"
}

/** The host identity in a device `authenticate` reply (`payloads.rs` `AuthHost`). */
@Serializable
data class AuthHost(val id: String, val displayName: String, val publicSpki: String, val generation: Long)

/** This device's registry state (`payloads.rs` `AuthDevice`). */
@Serializable
data class AuthDevice(val id: DeviceId, val approval: DeviceApproval, val access: DeviceAccess)

/** What this socket may do (`payloads.rs` `DeviceAuthCapabilities`). `write = false`: every mutation is `forbidden`. */
@Serializable
data class DeviceAuthCapabilities(val write: Boolean, val hostLocal: Boolean)

/** A host address advertised to an approved device (`payloads.rs` `Route`). */
@Serializable
data class Route(val url: String, val kind: RouteKind, val source: String)

/** Signed device `authenticate` reply (`payloads.rs` `DeviceAuthenticateReply`). */
@Serializable
data class DeviceAuthenticateReply(
    val routes: List<Route>? = null,
    val version: Int,
    val host: AuthHost,
    val device: AuthDevice,
    val capabilities: DeviceAuthCapabilities,
    val historyMode: HistoryMode? = null,
    val runtimePolicy: AcpRuntimePolicy? = null,
    val protocolVersion: Int? = null,
    val credential: String? = null,
    val approvalCode: String? = null,
    val changesRequested: Boolean = false,
    val canRequestChanges: Boolean = false,
) {
    override fun toString(): String =
        "DeviceAuthenticateReply(routes=$routes, version=$version, host=$host, device=$device, " +
            "capabilities=$capabilities, historyMode=$historyMode, runtimePolicy=$runtimePolicy, " +
            "protocolVersion=$protocolVersion, credential=${credential?.let { REDACTED }}, " +
            "approvalCode=${approvalCode?.let { REDACTED }}, changesRequested=$changesRequested, " +
            "canRequestChanges=$canRequestChanges)"
}

/** `get_auth_status` reply: the only data a pending device may read (`payloads.rs` `DeviceAuthStatus`). */
@Serializable
data class DeviceAuthStatus(val deviceId: DeviceId, val approval: DeviceApproval, val access: DeviceAccess)

/**
 * `devices.request_changes` reply (`payloads.rs` `DevicesRequestChangesReply`). [approvalCode]
 * is the six-digit code the owner checks on the computer; asking again while the request is
 * open returns the same code. It stays out of toString like the host's `Debug` impl.
 */
@Serializable
data class DevicesRequestChangesReply(val deviceId: DeviceId, val approvalCode: String) {
    override fun toString(): String = "DevicesRequestChangesReply(deviceId=$deviceId, approvalCode=$REDACTED)"
}
