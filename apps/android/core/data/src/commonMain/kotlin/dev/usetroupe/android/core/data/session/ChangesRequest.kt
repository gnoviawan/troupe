package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.model.DevicesRequestChangesReply
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.core.net.ws.WsResult

/**
 * Why the host refused `devices.request_changes`. The codes are the handler's refusals
 * (`src-tauri/src/web/auth/change_requests.rs` `request_device_changes`, `ws/devices.rs`
 * `handle_devices_request_changes`); the mapping matches the PWA's `changesRefusalFromCode`
 * (`src/renderer/lib/device-changes-request.ts`).
 */
enum class ChangesRefusalKind {
    /** `DEVICE_CHANGES_DENIED`: the owner declined; the host waits ten minutes before a new request. */
    Denied,

    /** `DEVICE_CHANGES_TOO_SOON`: a new code was asked for within a minute of the last one. */
    TooSoon,

    /** `DEVICE_CHANGES_HOST_VIEW_ONLY`: "Let my devices make changes" is off on the computer. */
    HostViewOnly,

    /** `REMOTE_POLICY_VIEW_ONLY`: administrator policy caps remote access at view only. */
    AdminViewOnly,

    /** `PAIRING_PENDING_LIMIT`: too many devices wait for the owner. */
    Busy,

    /**
     * Anything else: `DEVICE_CHANGES_NOT_ALLOWED` (not an approved view-only Troupe Connect
     * device), `DEVICE_NOT_FOUND`, `DEVICE_REVOKED`, `AUTH_UNAVAILABLE` (`auth/devices.rs`
     * `DEVICE_MANAGEMENT_UNAVAILABLE_CODE`), `unsupported` (a malformed payload,
     * `ws/devices.rs` `parse_payload`), or no answer at all.
     */
    Failed,
    ;

    /** Asking again may work later; only the two view-only switches rule it out. */
    val canAskAgain: Boolean get() = this != HostViewOnly && this != AdminViewOnly

    companion object {
        fun fromCode(code: String?): ChangesRefusalKind = when (code) {
            "DEVICE_CHANGES_DENIED" -> Denied
            "DEVICE_CHANGES_TOO_SOON" -> TooSoon
            "DEVICE_CHANGES_HOST_VIEW_ONLY" -> HostViewOnly
            "REMOTE_POLICY_VIEW_ONLY" -> AdminViewOnly
            "PAIRING_PENDING_LIMIT" -> Busy
            else -> Failed
        }
    }
}

/** The answer to `devices.request_changes`. */
sealed interface ChangesRequestResult {
    /** The request is open; [code] is the six-digit code the owner checks on the computer. */
    data class Requested(val code: String) : ChangesRequestResult {
        override fun toString(): String = "Requested(code=<redacted>)"
    }

    data class Refused(val kind: ChangesRefusalKind) : ChangesRequestResult

    companion object {
        fun of(result: WsResult<DevicesRequestChangesReply>): ChangesRequestResult = when (result) {
            is WsResult.Ok -> Requested(result.value.approvalCode)
            is WsResult.Err -> Refused(ChangesRefusalKind.fromCode(result.error.code.value))
            is WsResult.Failed -> Refused(ChangesRefusalKind.Failed)
        }
    }
}

/**
 * Asks [hostId]'s owner to let THIS device make changes. Sent as a plain request: the host
 * keeps it out of the command ledger (`command_ledger/class.rs` `Replay::Never`), and asking
 * again while the request is open returns the same code. The owner's answer arrives as a
 * `1012` close and a fresh `authenticate` ([dev.usetroupe.android.core.net.ws.ChangesRequestAuth]).
 */
suspend fun HostSessionManager.requestChanges(hostId: String): ChangesRequestResult {
    val connection = connection(hostId) ?: return ChangesRequestResult.Refused(ChangesRefusalKind.Failed)
    val result = connection.request(WsMethods.DevicesRequestChanges, Empty)
    ConnectionLog.record(
        hostId,
        when (result) {
            is WsResult.Ok -> "devices.request_changes answered with a code"
            is WsResult.Err -> "devices.request_changes refused (${result.error.code})"
            is WsResult.Failed -> "devices.request_changes failed (${result.failure})"
        },
    )
    return ChangesRequestResult.of(result)
}
