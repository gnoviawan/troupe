package dev.usetroupe.android.session

import dev.usetroupe.android.core.net.ws.EnrollmentSecret
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import java.util.concurrent.ConcurrentHashMap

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
class PendingEnrollments(private val clock: () -> Long = System::currentTimeMillis) : EnrollmentSource {
    private class Entry(val secret: EnrollmentSecret, val expiresAtMs: Long)

    private val entries = ConcurrentHashMap<String, Entry>()

    override suspend fun enrollmentSecret(hostId: String): EnrollmentSecret? {
        val entry = entries[hostId] ?: return null
        if (entry.expiresAtMs <= clock()) {
            entries.remove(hostId, entry)
            return null
        }
        return entry.secret
    }

    fun offerPairingCode(hostId: String, code: String) {
        entries[hostId] = Entry(EnrollmentSecret.PairingCode(code), clock() + PAIRING_CODE_TTL_MS)
    }

    fun offerConnectGrant(hostId: String, grant: String, expiresAtMs: Long) {
        entries[hostId] = Entry(EnrollmentSecret.ConnectGrant(grant), expiresAtMs)
    }

    /** The host answered (enrolled, pending or refused): the secret is spent either way. */
    fun clear(hostId: String) {
        entries.remove(hostId)
    }

    fun has(hostId: String): Boolean = entries[hostId]?.let { it.expiresAtMs > clock() } == true

    companion object {
        /** `pairing.rs:24`: a pairing code lives 120 s on the host. */
        const val PAIRING_CODE_TTL_MS = 120_000L
    }
}
