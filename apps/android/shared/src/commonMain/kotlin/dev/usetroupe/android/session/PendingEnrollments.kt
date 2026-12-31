package dev.usetroupe.android.session

import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.net.ws.EnrollmentSecret
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/**
 * The one-time secrets this device holds for hosts that have not issued it a credential yet:
 * a pairing code from a QR or link (120 s) or a Connect grant (5 min). The socket asks for one
 * only while no credential is stored (`HostConnection` handshake), so a secret is kept until it
 * expires or the host answers, not consumed on first read: a socket that drops mid-handshake
 * must be able to send it again.
 *
 * Memory only. A secret never touches disk and dies with the process, as connect-relay §1.3
 * asks of a pairing code.
 */
class PendingEnrollments(private val clock: () -> Long = ::epochMillis) : EnrollmentSource {
    private class Entry(val secret: EnrollmentSecret, val expiresAtMs: Long)

    private val entries = MutableStateFlow(emptyMap<String, Entry>())

    override suspend fun enrollmentSecret(hostId: String): EnrollmentSecret? {
        val entry = entries.value[hostId] ?: return null
        if (entry.expiresAtMs <= clock()) {
            entries.update { if (it[hostId] === entry) it - hostId else it }
            return null
        }
        return entry.secret
    }

    fun offerPairingCode(hostId: String, code: String) {
        keep(hostId, Entry(EnrollmentSecret.PairingCode(code), clock() + PAIRING_CODE_TTL_MS))
    }

    fun offerConnectGrant(hostId: String, grant: String, expiresAtMs: Long) {
        keep(hostId, Entry(EnrollmentSecret.ConnectGrant(grant), expiresAtMs))
    }

    private fun keep(hostId: String, entry: Entry) = entries.update { it + (hostId to entry) }

    /** The host answered (enrolled, pending or refused): the secret is spent either way. */
    fun clear(hostId: String) {
        entries.update { it - hostId }
    }

    fun has(hostId: String): Boolean = entries.value[hostId]?.let { it.expiresAtMs > clock() } == true

    companion object {
        /** `pairing.rs:24`: a pairing code lives 120 s on the host. */
        const val PAIRING_CODE_TTL_MS = 120_000L
    }
}
