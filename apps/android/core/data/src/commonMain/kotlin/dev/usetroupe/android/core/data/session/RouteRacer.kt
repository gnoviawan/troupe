package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.HostPin
import dev.usetroupe.android.core.net.ws.RefusalReason
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** What one probe of one route found. */
sealed interface ProbeOutcome<out C> {
    /**
     * The route answered and authenticated as [hostId] with [hostPublicSpki]. [pending] is a
     * device the host owner has not approved yet: the host is still the pinned one.
     */
    data class Authenticated<C>(
        val hostId: String,
        val hostPublicSpki: String,
        val connection: C,
        val pending: Boolean = false,
    ) : ProbeOutcome<C>

    /**
     * The route answered with a challenge naming [hostId], and this device holds no credential
     * to sign in with. The route reaches the host; nothing secret was sent on it.
     */
    data class Answered(val hostId: String) : ProbeOutcome<Nothing>

    data class Failed(val failure: RouteFailure.Reason) : ProbeOutcome<Nothing>
}

/** Why one route lost (connect-relay §3.2 step 6: the race error carries each failure). */
data class RouteFailure(val route: StoredRoute, val reason: Reason) {
    sealed interface Reason {
        /** No authenticated answer inside the probe deadline (3 s). */
        data object Timeout : Reason

        /** The route authenticated as another host, or with another key. */
        data class WrongHost(val hostId: String) : Reason

        /** The host refused this device on this route. */
        data class Refused(val reason: RefusalReason) : Reason

        /** The socket failed or closed before authenticating (429, 503, DNS, TLS, ...). */
        data class Dropped(val reason: DisconnectReason) : Reason
    }
}

/** Opens and authenticates one route. Cancelled when another route wins or the deadline passes. */
fun interface RouteProbe<C> {
    suspend fun probe(route: StoredRoute): ProbeOutcome<C>
}

/** How a race ended. */
sealed interface RaceResult<out C> {
    /** [connection] is null when the winner only [ProbeOutcome.Answered]. */
    data class Won<C>(
        val route: StoredRoute,
        val connection: C?,
        val pending: Boolean,
        val failures: List<RouteFailure>,
    ) : RaceResult<C>

    /** "no route authenticated as host {id}" (`route-racer.ts:213-219`), or no usable route at all. */
    data class NoRoute(val failures: List<RouteFailure>) : RaceResult<Nothing>
}

/** The racer's constants (`route-racer.ts:12-17`). */
data class RaceTiming(
    val fallbackDelayMs: Long = 250,
    val probeTimeoutMs: Long = 3_000,
    val maxConcurrent: Int = 3,
)

/**
 * Races planned routes: a port of `raceRoutes` (`src/renderer/lib/route-racer.ts:155-321`,
 * connect-relay §3.2 steps 3-6). Time is the caller's coroutine clock, so tests run it on
 * virtual time.
 *
 * - Undelayed candidates start at once, at most [RaceTiming.maxConcurrent] (capped at 3).
 * - Delayed candidates may start [RaceTiming.fallbackDelayMs] after the race starts. While one
 *   waits, the last free slot is kept for it so slow direct routes cannot starve the fallback.
 * - Each probe has [RaceTiming.probeTimeoutMs]. The first probe that authenticates as the
 *   pinned host id **and** key wins, or, for a device with no credential, the first that
 *   answers as the pinned host id; the others are cancelled. A wrong-host answer is a
 *   failure and its connection is closed; so is a winner that arrives after the race is decided.
 */
class RouteRacer<C>(
    private val probe: RouteProbe<C>,
    private val close: (C) -> Unit,
    private val timing: RaceTiming = RaceTiming(),
) {
    private sealed interface Event<out C> {
        data object FallbackOpen : Event<Nothing>

        data class Done<C>(val candidate: RouteCandidate, val outcome: ProbeOutcome<C>) : Event<C>
    }

    suspend fun race(pin: HostPin, plan: List<RouteCandidate>): RaceResult<C> {
        if (plan.isEmpty()) return RaceResult.NoRoute(emptyList())
        val maxConcurrent = timing.maxConcurrent.coerceIn(1, MAX_CONCURRENT_PROBES)
        val candidates = plan.toMutableList()
        val events = Channel<Event<C>>(Channel.UNLIMITED)
        val failures = mutableListOf<RouteFailure>()
        val probes = mutableMapOf<RouteCandidate, Job>()
        var next = 0
        var active = 0
        var completed = 0
        var fallbackOpen = false

        return coroutineScope {
            val fallbackTimer = if (candidates.any { it.delayed }) {
                launch {
                    delay(timing.fallbackDelayMs)
                    events.send(Event.FallbackOpen)
                }
            } else {
                null
            }

            fun start(candidate: RouteCandidate) {
                active++
                probes[candidate] = launch {
                    val outcome = try {
                        withTimeoutOrNull(timing.probeTimeoutMs) { probe.probe(candidate.route) }
                            ?: ProbeOutcome.Failed(RouteFailure.Reason.Timeout)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        ProbeOutcome.Failed(
                            RouteFailure.Reason.Dropped(DisconnectReason.Transport(e.message ?: simpleNameOf(e))),
                        )
                    }
                    // After the decision the channel is closed: a late winner closes itself.
                    if (events.trySend(Event.Done(candidate, outcome)).isFailure && outcome is ProbeOutcome.Authenticated) {
                        closeQuietly(outcome.connection)
                    }
                }
            }

            fun pump() {
                while (active < maxConcurrent && next < candidates.size) {
                    val pendingFallback = (next until candidates.size).firstOrNull { candidates[it].delayed }
                    if (pendingFallback != null && active >= maxConcurrent - 1) {
                        if (!fallbackOpen) return
                        val fallback = candidates.removeAt(pendingFallback)
                        candidates.add(next, fallback)
                    }
                    val candidate = candidates[next]
                    if (candidate.delayed && !fallbackOpen) return
                    next++
                    start(candidate)
                }
            }

            pump()
            var result: RaceResult<C>? = null
            while (result == null) {
                when (val event = events.receive()) {
                    Event.FallbackOpen -> {
                        fallbackOpen = true
                        pump()
                    }
                    is Event.Done -> {
                        active--
                        probes.remove(event.candidate)
                        val outcome = event.outcome
                        val failure = when {
                            outcome is ProbeOutcome.Failed -> outcome.failure
                            outcome is ProbeOutcome.Authenticated && !pin.matches(outcome) -> {
                                closeQuietly(outcome.connection)
                                RouteFailure.Reason.WrongHost(outcome.hostId)
                            }
                            outcome is ProbeOutcome.Answered && outcome.hostId != pin.hostId -> RouteFailure.Reason.WrongHost(outcome.hostId)
                            else -> null
                        }
                        if (failure == null) {
                            val route = event.candidate.route
                            result = when (outcome) {
                                is ProbeOutcome.Authenticated -> RaceResult.Won(route, outcome.connection, outcome.pending, failures.toList())
                                else -> RaceResult.Won(route, null, pending = false, failures = failures.toList())
                            }
                        } else {
                            failures += RouteFailure(event.candidate.route, failure)
                            completed++
                            if (completed == candidates.size) result = RaceResult.NoRoute(failures.toList())
                            else pump()
                        }
                    }
                }
            }
            fallbackTimer?.cancel()
            probes.values.forEach { it.cancel() }
            probes.clear()
            // A loser that authenticated between the decision and its cancellation is closed.
            events.close()
            while (true) {
                val late = events.tryReceive().getOrNull() ?: break
                val outcome = (late as? Event.Done)?.outcome
                if (outcome is ProbeOutcome.Authenticated) closeQuietly(outcome.connection)
            }
            checkNotNull(result)
        }
    }

    private fun HostPin.matches(outcome: ProbeOutcome.Authenticated<C>): Boolean =
        outcome.hostId == hostId && outcome.hostPublicSpki == hostPublicSpki

    private fun closeQuietly(connection: C) {
        try {
            close(connection)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // Best-effort cleanup of a losing socket.
        }
    }

    companion object {
        /** `ROUTE_MAX_CONCURRENT_PROBES` (`route-racer.ts:16`). */
        const val MAX_CONCURRENT_PROBES = 3
    }
}
