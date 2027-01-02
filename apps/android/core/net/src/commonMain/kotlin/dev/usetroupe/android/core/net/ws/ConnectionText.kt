package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.net.crypto.E2eeFailure

/**
 * Short, secret-free words for why a socket is not up: the connection log and the host row's
 * status line ("Relay refused (401)", "Handshake failed: the computer's key does not match").
 */
object ConnectionText {
    /** [via] names the route ("Relay", "Tunnel", "LAN"); it leads an HTTP refusal and follows anything else. */
    fun reason(reason: DisconnectReason, via: String? = null): String {
        if (reason is DisconnectReason.HttpRefused) {
            return "${via ?: "Server"} refused (${reason.code}${httpHint(reason.code)})"
        }
        val text = when (reason) {
            is DisconnectReason.Closed -> "Closed (${reason.code}${reason.reason.takeIf { it.isNotBlank() }?.let { " $it" }.orEmpty()})"
            DisconnectReason.AccessChanged -> "Access changed, signing in again"
            is DisconnectReason.Transport -> "Network error: ${reason.message}"
            is DisconnectReason.E2ee -> "Handshake failed: ${e2ee(reason.failure)}"
            DisconnectReason.HandshakeTimeout -> "Handshake timed out"
            DisconnectReason.ChallengeMissing -> "Handshake failed: no sign-in challenge"
            is DisconnectReason.AuthRetry -> "Sign-in retry (${reason.code})"
            DisconnectReason.Silent -> "No answer from the computer"
            DisconnectReason.ResubscribeStalled -> "Chats did not reload"
            DisconnectReason.Approved -> "Approved, signing in"
            DisconnectReason.RouteChanged -> "Switching route"
            is DisconnectReason.HttpRefused -> error("handled above")
        }
        return if (via == null) text else "$text · $via"
    }

    fun refusal(reason: RefusalReason): String = when (reason) {
        is RefusalReason.Revoked -> "Device revoked (${reason.code})"
        is RefusalReason.Rejected -> "Device rejected (${reason.code})"
        is RefusalReason.RePair -> "Pair again (${reason.code})"
        RefusalReason.HostKeyChanged -> "The computer's key changed"
        is RefusalReason.HostIdMismatch -> "Answered as another computer"
        is RefusalReason.ProtocolMismatch -> "Protocol mismatch: ${reason.message}"
        RefusalReason.RemotePolicyOff -> "Remote access is off"
        RefusalReason.NoCredential -> "Not paired and no Connect grant"
        RefusalReason.InsecureRoute -> "Plain http route skipped"
        is RefusalReason.InvalidRoute -> "No usable address"
        is RefusalReason.Unauthorized -> "Sign-in refused (${reason.code})"
    }

    private fun httpHint(code: Int): String = when (code) {
        401 -> ""
        403 -> ""
        404 -> " not found"
        429 -> " too many connections"
        503 -> " computer offline"
        in 520..530 -> " address unreachable"
        else -> ""
    }

    private fun e2ee(failure: E2eeFailure): String = when (failure) {
        E2eeFailure.UnsupportedHello -> "unexpected first frame"
        E2eeFailure.HostIdMismatch -> "wrong computer"
        E2eeFailure.HostKeyMismatch -> "the computer's key does not match"
        E2eeFailure.InvalidKey -> "invalid key"
        E2eeFailure.InvalidSignature -> "bad signature from the computer"
        E2eeFailure.InvalidFrame -> "malformed frame"
        E2eeFailure.OutOfOrder -> "frames out of order"
        E2eeFailure.TagMismatch -> "decryption failed"
        E2eeFailure.InvalidUtf8 -> "invalid text"
        E2eeFailure.SequenceExhausted -> "sequence exhausted"
        E2eeFailure.CryptoUnavailable -> "crypto unavailable"
    }
}
