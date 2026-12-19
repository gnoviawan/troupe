package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.net.crypto.DeviceSigner

/** A device credential the host issued once, in an enrollment `authenticate` reply (protocol.md §2.1). */
class HostCredential(val deviceId: DeviceId, val credential: String) {
    override fun equals(other: Any?): Boolean =
        other is HostCredential && other.deviceId == deviceId && other.credential == credential

    override fun hashCode(): Int = 31 * deviceId.hashCode() + credential.hashCode()

    override fun toString(): String = "HostCredential(deviceId=$deviceId, credential=<redacted>)"
}

/**
 * Per-host trust storage. `:core:data` (S1) implements it on encrypted storage; the socket
 * reads the credential before every `authenticate`, persists a newly issued one immediately,
 * and clears trust on a terminal refusal (connect-relay §1.3; Rune `device.rs` `enrolled`/`refused`).
 */
interface HostCredentialStore {
    suspend fun credential(hostId: String): HostCredential?

    suspend fun saveCredential(hostId: String, credential: HostCredential)

    /** Delete the host's credential (and, in S1, its device key) so the user re-pairs. */
    suspend fun clearTrust(hostId: String, reason: RefusalReason)
}

/** A one-time enrollment secret, used only while the host has issued no credential (connect-relay §1.3 table). */
sealed interface EnrollmentSecret {
    val value: String

    /** From `POST /v1/grants`; lives 5 minutes. */
    class ConnectGrant(override val value: String) : EnrollmentSecret {
        override fun toString(): String = "ConnectGrant(<redacted>)"
    }

    /** From a host QR or link; single use, 120 s. */
    class PairingCode(override val value: String) : EnrollmentSecret {
        override fun toString(): String = "PairingCode(<redacted>)"
    }
}

/** Supplies an enrollment secret when the store holds no credential for a host. */
fun interface EnrollmentSource {
    suspend fun enrollmentSecret(hostId: String): EnrollmentSecret?

    companion object {
        val None: EnrollmentSource = EnrollmentSource { null }
    }
}

/**
 * Who this device is to the host. [installId] is sent as `deviceId` until the host assigns a
 * registry id; [clientInstanceId] is one per process (connect-relay §1.2 "Install id").
 * [name] is at most 80 characters, [platform] `"android"` (connect-relay §1.3).
 */
class DeviceIdentity(
    val signer: DeviceSigner,
    val installId: DeviceId,
    val clientInstanceId: String,
    val name: String? = null,
    val platform: String = "android",
)

/** How an `authenticate` error is handled. */
internal sealed interface AuthRefusal {
    data class Terminal(val reason: RefusalReason) : AuthRefusal

    data class Retry(val code: String) : AuthRefusal
}

internal object AuthRefusals {
    /**
     * Classifies an `authenticate` or `get_auth_status` error. Trust-clearing codes follow Rune
     * `device.rs:814-826` `device_refusal_kind`; the challenge codes are `challenge.rs:28-36`.
     * A nonce that expired, replayed or could not be checked is retried on a fresh socket
     * with a fresh challenge.
     */
    fun classify(error: WsError): AuthRefusal {
        val code = error.code.value
        return when {
            code == "DEVICE_REVOKED" || code == "AUTH_REVOKED" -> AuthRefusal.Terminal(RefusalReason.Revoked(code))
            code == "DEVICE_REJECTED" || code == "AUTH_NOT_APPROVED" -> AuthRefusal.Terminal(RefusalReason.Rejected(code))
            code == "AUTH_WRONG_KEY" || code == "AUTH_UNKNOWN_CREDENTIAL" || code.startsWith("PAIRING_") ->
                AuthRefusal.Terminal(RefusalReason.RePair(code))
            code == "REMOTE_POLICY_OFF" -> AuthRefusal.Terminal(RefusalReason.RemotePolicyOff)
            code == "protocol_version_mismatch" -> AuthRefusal.Terminal(RefusalReason.ProtocolMismatch(error.message))
            code in RETRYABLE -> AuthRefusal.Retry(code)
            else -> AuthRefusal.Terminal(RefusalReason.Unauthorized(code, error.message))
        }
    }

    /** Pending-approval poll: only revoke, reject and re-pair codes stop it (Rune `ws.rs` `auth_status_replied`). */
    fun isTerminalForApproval(error: WsError): RefusalReason? =
        (classify(error) as? AuthRefusal.Terminal)?.reason?.takeIf { it.clearsTrust }

    private val RETRYABLE = setOf("AUTH_EXPIRED", "AUTH_REPLAY", "AUTH_UNAVAILABLE", "DEVICE_PENDING", "unauthorized")
}
