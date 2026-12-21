package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.AcpRuntimePolicy
import dev.usetroupe.android.core.model.AuthDevice
import dev.usetroupe.android.core.model.AuthHost
import dev.usetroupe.android.core.model.DeviceAuthCapabilities
import dev.usetroupe.android.core.model.HistoryMode
import dev.usetroupe.android.core.model.Route
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.net.crypto.E2eeFailure

/** Where one host's socket is. Exactly one state at a time; [HostConnection.state] publishes it. */
sealed interface ConnectionState {
    /** Not started, or stopped by the caller. */
    data object Offline : ConnectionState

    /** Opening the socket (and, on a relay route, the E2EE channel). */
    data object Connecting : ConnectionState

    /** The socket is open; waiting for `authChallenge` or the `authenticate` reply. */
    data object Authenticating : ConnectionState

    /**
     * Signed in, but the host owner has not approved this device yet. Show [approvalCode]
     * (a comparison code, never a secret) while the socket polls `get_auth_status`
     * (connect-relay §1.3, §1.5).
     */
    data class PendingApproval(val approvalCode: String?) : ConnectionState {
        override fun toString(): String = "PendingApproval(approvalCode=${approvalCode?.let { "<set>" }})"
    }

    /**
     * Authenticated, watches re-sent and the priority sessions resubscribed. [write] is the
     * host's `capabilities.write`: when false every mutating request is `forbidden`
     * (protocol.md §2.5), so the UI hides those actions.
     */
    data class Connected(val route: HostRoute, val write: Boolean, val session: AuthenticatedSession) : ConnectionState

    /** The socket dropped; the next attempt starts after [retryInMs] unless expedited. */
    data class Reconnecting(val attempt: Int, val reason: DisconnectReason, val retryInMs: Long) : ConnectionState

    /** Terminal until the caller acts (re-pair, change route, turn remote access on). */
    data class Refused(val reason: RefusalReason) : ConnectionState
}

/** What the `authenticate` reply granted this socket (`payloads.rs` `DeviceAuthenticateReply`). */
data class AuthenticatedSession(
    val host: AuthHost,
    val device: AuthDevice,
    val capabilities: DeviceAuthCapabilities,
    val historyMode: HistoryMode?,
    val runtimePolicy: AcpRuntimePolicy?,
    val routes: List<Route>,
    val changes: ChangesRequestAuth = ChangesRequestAuth.None,
)

/**
 * THIS device's request to make changes as one signed `authenticate` reply states it
 * (`payloads.rs` `DeviceAuthenticateReply`): [requested] is `changes_requested` (an approved
 * view-only device waits for the owner), [canRequest] is `can_request_changes` (a view-only
 * Troupe Connect device with no open request may send `devices.request_changes`). [code] is
 * `approval_code`, set only on the reply that created or renewed the request. It is a
 * comparison code the owner checks, so it stays out of toString like every other code.
 */
data class ChangesRequestAuth(val requested: Boolean, val canRequest: Boolean, val code: String?) {
    override fun toString(): String =
        "ChangesRequestAuth(requested=$requested, canRequest=$canRequest, code=${code?.let { "<set>" }})"

    companion object {
        val None = ChangesRequestAuth(requested = false, canRequest = false, code = null)
    }
}

/** Why a socket ended in a way that is retried. */
sealed interface DisconnectReason {
    /** The host or relay closed the socket (`1001` going away, `1012`/`1013` relay, `1000`). */
    data class Closed(val code: Int, val reason: String) : DisconnectReason

    /** `1012` from the host: device access changed; reconnect and re-authenticate (reader.rs:53-80). */
    data object AccessChanged : DisconnectReason

    /** The transport failed (DNS, TLS, reset). */
    data class Transport(val message: String) : DisconnectReason

    /** The upgrade was refused with an HTTP status: 429 (relay budget), 503 (relay offline), 404. */
    data class HttpRefused(val code: Int, val retryAfterMs: Long?) : DisconnectReason

    /** The E2EE channel refused a frame; the relay socket was closed (C1 follow-up). */
    data class E2ee(val failure: E2eeFailure) : DisconnectReason

    /** Upgrade + `authenticate` did not finish inside the handshake budget. */
    data object HandshakeTimeout : DisconnectReason

    /** The host sent no `authChallenge` in time; an enrolled device has no fallback (`DEVICE_CHALLENGE_MISSING`). */
    data object ChallengeMissing : DisconnectReason

    /** A retryable `authenticate` refusal (`AUTH_EXPIRED`, `AUTH_REPLAY`, `AUTH_UNAVAILABLE`, ...). */
    data class AuthRetry(val code: String) : DisconnectReason

    /** No host frame within the silence window and its probe. */
    data object Silent : DisconnectReason

    /** A resubscribe made no progress in the background pass; the socket is replaced (React step 7). */
    data object ResubscribeStalled : DisconnectReason

    /** The device was approved while pending: reconnect with the stored credential. */
    data object Approved : DisconnectReason

    /** The caller switched routes. */
    data object RouteChanged : DisconnectReason
}

/** Why a connection stopped for good. */
sealed interface RefusalReason {
    /** Clears the stored trust for the host (connect-relay §1.3 "Credential lifetime"; #2922). */
    val clearsTrust: Boolean get() = false

    /** `AUTH_REVOKED` / `DEVICE_REVOKED`, or close code `4001`. */
    data class Revoked(val code: String) : RefusalReason {
        override val clearsTrust: Boolean get() = true
    }

    /** `DEVICE_REJECTED` / `AUTH_NOT_APPROVED`, or approval answered `rejected`. */
    data class Rejected(val code: String) : RefusalReason {
        override val clearsTrust: Boolean get() = true
    }

    /** `AUTH_WRONG_KEY`, `AUTH_UNKNOWN_CREDENTIAL`, `PAIRING_*`: pair again. */
    data class RePair(val code: String) : RefusalReason {
        override val clearsTrust: Boolean get() = true
    }

    /** The host's key differs from the pin: never sign, never send a credential. */
    data object HostKeyChanged : RefusalReason

    /** The route answered as a different host. */
    data class HostIdMismatch(val actual: String) : RefusalReason

    /** `protocol_version_mismatch`: exact match only (protocol.md §1.2). */
    data class ProtocolMismatch(val message: String) : RefusalReason

    /** `REMOTE_POLICY_OFF`: remote access is off on the host. */
    data object RemotePolicyOff : RefusalReason

    /** No stored credential and no enrollment secret. */
    data object NoCredential : RefusalReason

    /** A plain `ws://` route without `allowInsecureLan`. */
    data object InsecureRoute : RefusalReason

    data class InvalidRoute(val url: String) : RefusalReason

    /** Any other non-retryable `authenticate` refusal (`AUTH_INVALID_*`, ...). */
    data class Unauthorized(val code: String, val message: String) : RefusalReason
}

/** The outcome of a request. */
sealed interface WsResult<out T> {
    data class Ok<T>(val value: T, val visibleAt: Long? = null) : WsResult<T>

    /** The host answered `ok: false`. */
    data class Err(val error: WsError) : WsResult<Nothing>

    /** No usable answer. */
    data class Failed(val failure: RequestFailure) : WsResult<Nothing>
}

enum class RequestFailure {
    /** No reply inside the budget. */
    Timeout,

    /** The socket dropped before the reply. */
    Closed,

    /** The reply did not decode into the method's type. */
    Malformed,

    /** The command outlived the journal retention without a terminal answer. */
    Expired,

    /** The connection is refused or stopped. */
    NotConnected,
}
