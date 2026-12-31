package dev.usetroupe.android.connect

import dev.usetroupe.android.core.net.connect.ConnectClient
import dev.usetroupe.android.core.net.connect.ConnectEntitlement
import dev.usetroupe.android.core.net.connect.ConnectError
import dev.usetroupe.android.core.net.connect.ConnectFleet
import dev.usetroupe.android.core.net.connect.ConnectResult
import dev.usetroupe.android.core.net.connect.ConnectUser
import dev.usetroupe.android.core.net.connect.PollState
import dev.usetroupe.android.core.net.crypto.DeviceSigner

/** The first step of browser-poll sign-in, in app terms (K1 `SignInStart`). */
class SignInTicket(val pollId: String, val pollSecret: String, val startUrl: String, val expiresAtMs: Long) {
    override fun toString(): String = "SignInTicket(pollId=$pollId, expiresAtMs=$expiresAtMs)"
}

/** One poll answer (K1 `PollState`), with the session already unpacked. */
sealed interface PollOutcome {
    data object Pending : PollOutcome

    class Authenticated(
        val sessionToken: String,
        val issuerPublicSpki: String,
        val user: ConnectUser,
        val entitlement: ConnectEntitlement,
    ) : PollOutcome {
        override fun toString(): String = "Authenticated(login=${user.githubLogin})"
    }

    /** Terminal: expired, cancelled in the browser, or refused. */
    data object Ended : PollOutcome
}

/** A grant to use once as the `connectGrant` enrollment secret. */
class GrantTicket(val connectGrant: String, val expiresAtMs: Long) {
    override fun toString(): String = "GrantTicket(expiresAtMs=$expiresAtMs)"
}

/**
 * The Connect calls the app makes, as a seam over K1's [ConnectClient] (whose reply types have
 * internal constructors, so tests could not fake them). Every call returns a value; a failure is
 * [ConnectResult.Failure] with a typed [ConnectError], never an exception.
 */
interface ConnectGateway {
    val connectUrl: String

    suspend fun startSignIn(): ConnectResult<SignInTicket>

    suspend fun poll(ticket: SignInTicket): ConnectResult<PollOutcome>

    suspend fun fleet(sessionToken: String): ConnectResult<ConnectFleet>

    suspend fun createGrant(sessionToken: String, hostId: String, signer: DeviceSigner): ConnectResult<GrantTicket>

    suspend fun logout(sessionToken: String): ConnectResult<Unit>
}

/** [ConnectGateway] over the shipped client. */
class ClientConnectGateway(private val client: ConnectClient) : ConnectGateway {
    override val connectUrl: String get() = client.baseUrl

    override suspend fun startSignIn(): ConnectResult<SignInTicket> = when (val r = client.startSignIn()) {
        is ConnectResult.Failure -> r
        is ConnectResult.Success -> ConnectResult.Success(
            SignInTicket(r.value.pollId, r.value.pollSecret, r.value.startUrl, r.value.expiresAtMs),
        )
    }

    override suspend fun poll(ticket: SignInTicket): ConnectResult<PollOutcome> =
        when (val r = client.pollSignIn(ticket.pollId, ticket.pollSecret)) {
            is ConnectResult.Failure -> r
            is ConnectResult.Success -> ConnectResult.Success(
                when (val state = r.value) {
                    PollState.Pending -> PollOutcome.Pending
                    is PollState.Authenticated -> PollOutcome.Authenticated(
                        sessionToken = state.session.sessionToken,
                        issuerPublicSpki = state.session.issuerPublicSpki,
                        user = state.session.user,
                        entitlement = state.session.entitlement,
                    )
                    PollState.Expired, PollState.Denied -> PollOutcome.Ended
                },
            )
        }

    override suspend fun fleet(sessionToken: String): ConnectResult<ConnectFleet> = client.fleet(sessionToken)

    override suspend fun createGrant(
        sessionToken: String,
        hostId: String,
        signer: DeviceSigner,
    ): ConnectResult<GrantTicket> = when (val r = client.createGrant(sessionToken, hostId, signer)) {
        is ConnectResult.Failure -> r
        is ConnectResult.Success -> ConnectResult.Success(GrantTicket(r.value.connectGrant, r.value.expiresAtMs))
    }

    override suspend fun logout(sessionToken: String): ConnectResult<Unit> = client.logout(sessionToken)
}
