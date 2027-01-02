package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.net.connect.ConnectEntitlement
import dev.usetroupe.android.core.net.connect.ConnectUser

/**
 * The signed-in Connect account as this device remembers it (spec §6.1, §6.2).
 *
 * [sessionToken] is a `tcs_…` bearer token that lives 30 days with no refresh
 * (`infra/connect/src/types.ts:125`), so the store records [expiresAtMs] beside it and callers
 * must not use an expired session. It is a secret: it is sealed before it touches disk, and
 * it is kept out of every `toString`.
 */
data class StoredConnectSession(
    /** Connect origin the token belongs to, without a trailing slash. */
    val connectUrl: String,
    val sessionToken: String,
    val issuerPublicSpki: String,
    val user: ConnectUser,
    val entitlement: ConnectEntitlement,
    val savedAtMs: Long,
    val expiresAtMs: Long,
) {
    fun isExpiredAt(nowMs: Long): Boolean = expiresAtMs <= nowMs

    /** Same session with a later expiry, for a caller that refreshed nothing but the clock. */
    fun withExpiry(expiresAtMs: Long): StoredConnectSession = copy(expiresAtMs = expiresAtMs)

    override fun toString(): String =
        "StoredConnectSession(connectUrl=$connectUrl, githubLogin=${user.githubLogin}, " +
            "plan=${entitlement.plan}, savedAtMs=$savedAtMs, expiresAtMs=$expiresAtMs, " +
            "sessionToken=<redacted>)"

    companion object {
        /** 30 days, matching the Worker's fixed session lifetime. */
        const val TOKEN_LIFETIME_MS = 30L * 24 * 60 * 60 * 1000

        fun of(
            connectUrl: String,
            sessionToken: String,
            issuerPublicSpki: String,
            user: ConnectUser,
            entitlement: ConnectEntitlement,
            nowMs: Long,
        ): StoredConnectSession =
            StoredConnectSession(
                connectUrl = connectUrl,
                sessionToken = sessionToken,
                issuerPublicSpki = issuerPublicSpki,
                user = user,
                entitlement = entitlement,
                savedAtMs = nowMs,
                expiresAtMs = nowMs + TOKEN_LIFETIME_MS,
            )
    }
}
