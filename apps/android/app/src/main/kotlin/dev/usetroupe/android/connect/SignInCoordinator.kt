package dev.usetroupe.android.connect

import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.net.connect.ConnectError
import dev.usetroupe.android.core.net.connect.ConnectResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Where browser-poll sign-in stands. */
sealed interface SignInState {
    data object Idle : SignInState

    /** `POST /v1/auth/poll` in flight. */
    data object Starting : SignInState

    /** The browser is open on [startUrl]; polling. */
    data class Waiting(val startUrl: String) : SignInState

    /** Signed in; the session is stored. */
    data object Done : SignInState

    data class Failed(val message: String) : SignInState
}

/** Sign-in as the hosts ViewModel drives it. */
interface SignInPort {
    val state: StateFlow<SignInState>

    fun start()

    fun reopenBrowser()

    fun pollNow()

    fun cancel()

    fun reset()
}

/** Where a signed-in session goes; the app stores it sealed (`ConnectSessionStore`). */
fun interface SignInSink {
    suspend fun signedIn(outcome: PollOutcome.Authenticated, connectUrl: String)
}

/**
 * Browser-poll sign-in (connect-relay §2.2, React `client.ts:399-495`): start a poll, open
 * its page in a Custom Tab ([openUrl]), then poll every [intervalMs] and at once on
 * [pollNow] (the activity calls it from `onResume`, when the user comes back from the browser).
 * Transient failures (network, 5xx, rate limits) are retried until [deadlineMs] after the
 * start; an expired or cancelled poll ends it. [cancel] stops polling; the browser tab is the
 * user's to close.
 */
class SignInCoordinator(
    private val gateway: ConnectGateway,
    private val sink: SignInSink,
    private val scope: CoroutineScope,
    private val clock: () -> Long = ::epochMillis,
    private val intervalMs: Long = POLL_INTERVAL_MS,
    private val deadlineMs: Long = DEADLINE_MS,
) : SignInPort {
    private val _state = MutableStateFlow<SignInState>(SignInState.Idle)
    override val state: StateFlow<SignInState> = _state.asStateFlow()

    private val _openUrl = MutableSharedFlow<String>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** URLs to open in a Custom Tab: the sign-in page, once per start or "Continue to GitHub". */
    val openUrl: SharedFlow<String> = _openUrl.asSharedFlow()

    private val wake = Channel<Unit>(Channel.CONFLATED)
    private var job: Job? = null

    override fun start() {
        if (job?.isActive == true) return
        job = scope.launch { run() }
    }

    /** Re-open the sign-in page while waiting. */
    override fun reopenBrowser() {
        (_state.value as? SignInState.Waiting)?.let { _openUrl.tryEmit(it.startUrl) }
    }

    /** Poll at once (the app came back to the foreground). */
    override fun pollNow() {
        wake.trySend(Unit)
    }

    override fun cancel() {
        job?.cancel()
        job = null
        _state.value = SignInState.Idle
    }

    /** Clears a failure so the gate shows its idle state. */
    override fun reset() {
        if (job?.isActive != true) _state.value = SignInState.Idle
    }

    private suspend fun run() {
        _state.value = SignInState.Starting
        val started = clock()
        val ticket = when (val result = gateway.startSignIn()) {
            is ConnectResult.Failure -> {
                _state.value = SignInState.Failed(messageFor(result.error))
                return
            }
            is ConnectResult.Success -> result.value
        }
        _state.value = SignInState.Waiting(ticket.startUrl)
        _openUrl.tryEmit(ticket.startUrl)
        while (true) {
            withTimeoutOrNull(intervalMs) { wake.receive() }
            if (clock() - started >= deadlineMs) {
                _state.value = SignInState.Failed(ERROR_TIMED_OUT)
                return
            }
            when (val result = gateway.poll(ticket)) {
                is ConnectResult.Failure -> {
                    if (!isTransient(result.error)) {
                        _state.value = SignInState.Failed(messageFor(result.error))
                        return
                    }
                }
                is ConnectResult.Success -> when (val outcome = result.value) {
                    PollOutcome.Pending -> Unit
                    PollOutcome.Ended -> {
                        _state.value = SignInState.Failed(ERROR_EXPIRED)
                        return
                    }
                    is PollOutcome.Authenticated -> {
                        sink.signedIn(outcome, gateway.connectUrl)
                        _state.value = SignInState.Done
                        return
                    }
                }
            }
        }
    }

    private fun isTransient(error: ConnectError): Boolean =
        error is ConnectError.Network || error is ConnectError.ServerError || error is ConnectError.RateLimited

    private fun messageFor(error: ConnectError): String = when (error) {
        is ConnectError.Network, is ConnectError.ServerError, is ConnectError.RateLimited -> ERROR_UNREACHABLE
        else -> ERROR_SIGN_IN
    }

    companion object {
        /** `client.ts:437`: poll every 1.5 s. */
        const val POLL_INTERVAL_MS = 1_500L

        /** `client.ts:399-403`: give up 240 s after the start. */
        const val DEADLINE_MS = 240_000L

        /** `HostsCopy.ERROR_CONNECT_SIGN_IN` / `ERROR_CONNECT_UNREACHABLE`, the PWA's gate copy. */
        const val ERROR_SIGN_IN = "Could not sign in to Troupe Connect."
        const val ERROR_UNREACHABLE = "Could not reach Troupe Connect. Try again."
        const val ERROR_EXPIRED = "Sign-in expired or was cancelled. Try again."
        const val ERROR_TIMED_OUT = "Sign-in timed out. Try again."
    }
}
