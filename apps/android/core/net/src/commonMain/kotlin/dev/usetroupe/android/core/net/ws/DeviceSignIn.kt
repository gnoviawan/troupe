package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.AuthChallenge
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceAuthenticatePayload
import dev.usetroupe.android.core.model.DeviceAuthenticateReply
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.net.crypto.AuthCarrier
import dev.usetroupe.android.core.net.crypto.DeviceAuthTranscript
import dev.usetroupe.android.core.net.crypto.DeviceChallenge
import dev.usetroupe.android.core.net.crypto.HostKeyChangedException
import dev.usetroupe.android.core.net.crypto.UnsupportedChallengeVersionException

/**
 * The signed device `authenticate` both host sockets share (connect-relay §1.3; protocol.md
 * §2.1): check the challenge names the pinned host and the socket's carrier, sign the v2
 * transcript with the stored credential (or the one-time enrollment secret), then check the
 * reply names the pinned host and key and persist a newly issued credential before anything
 * else. `/terminal/ws` passes [EnrollmentSource.None]: a pairing code or grant is redeemed once,
 * on `/ws` (Rune `terminal_auth.rs:27-29`).
 */
class DeviceSignIn(
    private val pin: HostPin,
    private val identity: DeviceIdentity,
    private val credentials: HostCredentialStore,
    private val enrollment: EnrollmentSource = EnrollmentSource.None,
) {
    sealed interface Prepared {
        /** [secretKind] names what signed it, for [dev.usetroupe.android.core.net.log.ConnectionLog]. */
        class Ready(val payload: DeviceAuthenticatePayload, val secretKind: String) : Prepared {
            override fun toString(): String = "Ready(secretKind=$secretKind)"
        }

        data class Refused(val reason: RefusalReason) : Prepared
    }

    sealed interface Outcome {
        data class Approved(val session: AuthenticatedSession) : Outcome

        data class Pending(val approvalCode: String?) : Outcome {
            override fun toString(): String = "Pending(approvalCode=${approvalCode?.let { "<set>" }})"
        }

        data class Refused(val reason: RefusalReason) : Outcome

        data class Retry(val reason: DisconnectReason) : Outcome
    }

    /** The `authenticate` payload answering [challenge] on a socket of [carrier]. */
    suspend fun prepare(challenge: AuthChallenge, carrier: AuthCarrier): Prepared {
        if (challenge.hostId != pin.hostId) return Prepared.Refused(RefusalReason.HostIdMismatch(challenge.hostId))
        // `/ws` is issued carrier `ws` (`ws/relay/mod.rs:235-255`), `/terminal/ws` carrier
        // `terminal/ws` (`terminal_ws.rs:319-325`); anything else is not ours to sign.
        if (AuthCarrier.fromWire(challenge.carrier) != carrier) {
            return Prepared.Refused(RefusalReason.ProtocolMismatch("challenge carrier ${challenge.carrier}"))
        }
        val stored = credentials.credential(pin.hostId)
        val enroll = if (stored == null) enrollment.enrollmentSecret(pin.hostId) else null
        val secret = stored?.credential ?: enroll?.value ?: return Prepared.Refused(RefusalReason.NoCredential)
        val signature = try {
            DeviceAuthTranscript.sign(
                identity.signer,
                DeviceChallenge(challenge.version, challenge.hostId, carrier, challenge.nonce, challenge.publicSpki),
                secret,
                pinnedHostPublicSpki = pin.hostPublicSpki,
            )
        } catch (_: HostKeyChangedException) {
            return Prepared.Refused(RefusalReason.HostKeyChanged)
        } catch (e: UnsupportedChallengeVersionException) {
            return Prepared.Refused(RefusalReason.ProtocolMismatch("challenge version ${e.version}"))
        }
        val payload = DeviceAuthenticatePayload(
            clientInstanceId = identity.clientInstanceId,
            deviceId = stored?.deviceId ?: identity.installId,
            credential = stored?.credential,
            publicSpki = identity.signer.publicSpki,
            signature = signature,
            pairingCode = (enroll as? EnrollmentSecret.PairingCode)?.value,
            connectGrant = (enroll as? EnrollmentSecret.ConnectGrant)?.value,
            name = identity.name,
            platform = identity.platform,
        )
        val secretKind = when {
            stored != null -> "credential"
            enroll is EnrollmentSecret.ConnectGrant -> "connectGrant"
            enroll is EnrollmentSecret.PairingCode -> "pairingCode"
            else -> "none"
        }
        return Prepared.Ready(payload, secretKind)
    }

    /** A refused `authenticate`. */
    fun refused(error: WsError): Outcome = when (val refusal = AuthRefusals.classify(error)) {
        is AuthRefusal.Terminal -> Outcome.Refused(refusal.reason)
        is AuthRefusal.Retry -> Outcome.Retry(DisconnectReason.AuthRetry(refusal.code))
    }

    /** An accepted `authenticate`; [body] is null when the reply did not decode. */
    suspend fun accepted(body: DeviceAuthenticateReply?): Outcome {
        body ?: return Outcome.Retry(DisconnectReason.Transport("malformed authenticate reply"))
        // The authenticated host must still be the pinned one (Rune `ws.rs` pinned-key check).
        if (body.host.id != pin.hostId) return Outcome.Refused(RefusalReason.HostIdMismatch(body.host.id))
        if (body.host.publicSpki != pin.hostPublicSpki) return Outcome.Refused(RefusalReason.HostKeyChanged)
        // Issued once: persist it before anything else (connect-relay §1.3).
        body.credential?.let { credentials.saveCredential(pin.hostId, HostCredential(body.device.id, it)) }
        return when (body.device.approval) {
            DeviceApproval.Approved -> Outcome.Approved(
                AuthenticatedSession(
                    host = body.host,
                    device = body.device,
                    capabilities = body.capabilities,
                    historyMode = body.historyMode,
                    runtimePolicy = body.runtimePolicy,
                    routes = body.routes.orEmpty(),
                    changes = ChangesRequestAuth(
                        requested = body.changesRequested,
                        canRequest = body.canRequestChanges,
                        code = body.approvalCode?.takeIf { it.isNotEmpty() },
                    ),
                ),
            )
            DeviceApproval.Pending -> Outcome.Pending(body.approvalCode?.takeIf { it.isNotEmpty() })
            else -> Outcome.Refused(RefusalReason.Rejected("DEVICE_REJECTED"))
        }
    }
}
