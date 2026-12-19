package dev.usetroupe.android.connect

import dev.usetroupe.android.core.net.connect.ConnectEntitlement
import dev.usetroupe.android.core.net.connect.ConnectError
import dev.usetroupe.android.core.net.connect.ConnectFleet
import dev.usetroupe.android.core.net.connect.ConnectResult
import dev.usetroupe.android.core.net.connect.ConnectUser
import dev.usetroupe.android.core.net.crypto.DeviceSigner
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class SignInCoordinatorTest {
    private class FakeGateway : ConnectGateway {
        override val connectUrl = "https://connect.usetroupe.dev"
        var start: ConnectResult<SignInTicket> = ConnectResult.Success(SignInTicket("poll-1", "secret", "https://github.com/login", 0))
        val answers = ArrayDeque<ConnectResult<PollOutcome>>()
        var polls = 0

        override suspend fun startSignIn() = start

        override suspend fun poll(ticket: SignInTicket): ConnectResult<PollOutcome> {
            polls++
            return answers.removeFirstOrNull() ?: ConnectResult.Success(PollOutcome.Pending)
        }

        override suspend fun fleet(sessionToken: String): ConnectResult<ConnectFleet> = error("unused")

        override suspend fun createGrant(sessionToken: String, hostId: String, signer: DeviceSigner): ConnectResult<GrantTicket> = error("unused")

        override suspend fun logout(sessionToken: String): ConnectResult<Unit> = ConnectResult.Success(Unit)
    }

    private val authenticated = PollOutcome.Authenticated(
        sessionToken = "tcs_token",
        issuerPublicSpki = "issuer",
        user = ConnectUser(1, "octo"),
        entitlement = ConnectEntitlement("free", maxHosts = 3),
    )

    private fun TestScope.coordinator(gateway: FakeGateway, sink: SignInSink) =
        SignInCoordinator(gateway, sink, backgroundScope, clock = { testScheduler.currentTime }, intervalMs = 1_500, deadlineMs = 240_000)

    @Test
    fun opensTheBrowserThenPollsUntilSignedIn() = runTest {
        val gateway = FakeGateway()
        gateway.answers += ConnectResult.Success(PollOutcome.Pending)
        gateway.answers += ConnectResult.Failure(ConnectError.Network(IOException("offline")))
        gateway.answers += ConnectResult.Success(authenticated)
        val stored = mutableListOf<String>()
        val signIn = coordinator(gateway) { outcome, _ -> stored += outcome.sessionToken }
        val opened = mutableListOf<String>()
        backgroundScope.launch { signIn.openUrl.collect { opened += it } }
        runCurrent()

        signIn.start()
        runCurrent()
        assertEquals(SignInState.Waiting("https://github.com/login"), signIn.state.value)
        assertEquals(listOf("https://github.com/login"), opened)

        advanceTimeBy(1_501)
        assertEquals(1, gateway.polls)
        advanceTimeBy(1_500)
        // A network failure is transient: still waiting.
        assertTrue(signIn.state.value is SignInState.Waiting)
        advanceTimeBy(1_500)
        assertEquals(SignInState.Done, signIn.state.value)
        assertEquals(listOf("tcs_token"), stored)
    }

    @Test
    fun comingBackFromTheBrowserPollsAtOnce() = runTest {
        val gateway = FakeGateway()
        val signIn = coordinator(gateway) { _, _ -> }
        signIn.start()
        runCurrent()
        assertEquals(0, gateway.polls)
        gateway.answers += ConnectResult.Success(authenticated)
        signIn.pollNow()
        runCurrent()
        assertEquals(1, gateway.polls)
        assertEquals(SignInState.Done, signIn.state.value)
    }

    @Test
    fun anEndedPollFailsWithTheExpiredCopy() = runTest {
        val gateway = FakeGateway()
        gateway.answers += ConnectResult.Success(PollOutcome.Ended)
        val signIn = coordinator(gateway) { _, _ -> }
        signIn.start()
        advanceTimeBy(1_501)
        assertEquals(SignInState.Failed(SignInCoordinator.ERROR_EXPIRED), signIn.state.value)
    }

    @Test
    fun givesUpAtTheDeadline() = runTest {
        val gateway = FakeGateway()
        val signIn = coordinator(gateway) { _, _ -> }
        signIn.start()
        advanceTimeBy(240_000 + 1_501)
        assertEquals(SignInState.Failed(SignInCoordinator.ERROR_TIMED_OUT), signIn.state.value)
    }

    @Test
    fun anUnreachableStartFailsAndCancelReturnsToIdle() = runTest {
        val gateway = FakeGateway()
        gateway.start = ConnectResult.Failure(ConnectError.ServerError(503, null))
        val signIn = coordinator(gateway) { _, _ -> }
        signIn.start()
        runCurrent()
        assertEquals(SignInState.Failed(SignInCoordinator.ERROR_UNREACHABLE), signIn.state.value)
        signIn.reset()
        assertEquals(SignInState.Idle, signIn.state.first())

        gateway.start = ConnectResult.Success(SignInTicket("poll-2", "s", "https://github.com/login", 0))
        signIn.start()
        runCurrent()
        signIn.cancel()
        advanceTimeBy(10_000)
        assertEquals(SignInState.Idle, signIn.state.value)
        assertEquals(0, gateway.polls)
    }
}
