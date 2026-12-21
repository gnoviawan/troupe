package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.testing.synchronizedList
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.HostPin
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** Race rules: a port of `raceRoutes` (`route-racer.ts:155-321`), on virtual time. */
@OptIn(ExperimentalCoroutinesApi::class)
class RouteRacerTest {
    private val pin = HostPin("host-a", "spki-a")

    private val lan1 = StoredRoute("http://10.0.0.1", ConnectRouteKind.LAN)
    private val lan2 = StoredRoute("http://10.0.0.2", ConnectRouteKind.LAN)
    private val lan3 = StoredRoute("http://10.0.0.3", ConnectRouteKind.LAN)
    private val tunnel = StoredRoute("https://studio.usetroupe.dev", ConnectRouteKind.TUNNEL)
    private val relay = StoredRoute("https://connect.usetroupe.dev", ConnectRouteKind.RELAY)

    private class Conn(val url: String) {
        var closed = false
    }

    /** A scripted probe per URL: how long it takes, and what it answers. */
    private inner class Script {
        val started: MutableList<Pair<String, Long>> = synchronizedList(mutableListOf())
        val cancelled: MutableList<String> = synchronizedList(mutableListOf())
        val conns = mutableListOf<Conn>()
        val behaviours = mutableMapOf<String, suspend () -> ProbeOutcome<Conn>>()

        fun ok(route: StoredRoute, afterMs: Long, hostId: String = pin.hostId, spki: String = pin.hostPublicSpki) {
            behaviours[route.url] = {
                delay(afterMs)
                ProbeOutcome.Authenticated(hostId, spki, Conn(route.url).also { conns += it })
            }
        }

        fun fail(route: StoredRoute, afterMs: Long) {
            behaviours[route.url] = {
                delay(afterMs)
                ProbeOutcome.Failed(RouteFailure.Reason.Dropped(DisconnectReason.Transport("refused")))
            }
        }

        fun answered(route: StoredRoute, afterMs: Long, hostId: String = pin.hostId) {
            behaviours[route.url] = {
                delay(afterMs)
                ProbeOutcome.Answered(hostId)
            }
        }

        fun hang(route: StoredRoute) {
            behaviours[route.url] = { awaitCancellation() }
        }

        fun racer(test: TestScope, timing: RaceTiming = RaceTiming()) = RouteRacer(
            probe = RouteProbe { route ->
                started += route.url to test.testScheduler.currentTime
                try {
                    behaviours.getValue(route.url)()
                } catch (e: CancellationException) {
                    cancelled += route.url
                    throw e
                }
            },
            close = { it.closed = true },
            timing = timing,
        )
    }

    private fun plan(vararg routes: StoredRoute) = RoutePlanner.plan(routes.toList())

    @Test
    fun theFirstAuthenticatedProbeWinsAndTheOthersAreCancelled() = runTest {
        val script = Script()
        script.ok(lan1, afterMs = 400)
        script.ok(lan2, afterMs = 100)
        script.hang(tunnel)

        val result = script.racer(this).race(pin, plan(lan1, lan2, tunnel))

        result as RaceResult.Won
        assertEquals(lan2, result.route)
        assertEquals(100L, currentTime)
        assertTrue(script.cancelled.containsAll(listOf(lan1.url)), "slower probes are cancelled: ${script.cancelled}")
    }

    @Test
    fun fallbacksStartOnlyAfterTheFallbackDelay() = runTest {
        val script = Script()
        script.fail(lan1, afterMs = 10)
        script.ok(tunnel, afterMs = 5)

        val result = script.racer(this).race(pin, plan(tunnel, lan1))

        result as RaceResult.Won
        assertEquals(tunnel, result.route)
        assertEquals(listOf(lan1.url to 0L, tunnel.url to 250L), script.started.toList())
        assertEquals(1, result.failures.size)
    }

    @Test
    fun atMostThreeProbesRunAndTheLastSlotIsKeptForAWaitingFallback() = runTest {
        val script = Script()
        listOf(lan1, lan2, lan3).forEach(script::hang)
        script.ok(relay, afterMs = 50)
        val racer = script.racer(this, RaceTiming(maxConcurrent = 10))

        val race = async { racer.race(pin, plan(lan1, lan2, lan3, relay)) }
        runCurrent()
        // Two direct probes; the third slot waits for the delayed relay.
        assertEquals(listOf(lan1.url, lan2.url), script.started.map { it.first })

        advanceTimeBy(251)
        runCurrent()
        assertEquals(listOf(lan1.url, lan2.url, relay.url), script.started.map { it.first })

        val result = race.await()
        result as RaceResult.Won
        assertEquals(relay, result.route)
        assertTrue(lan3.url !in script.started.map { it.first })
    }

    @Test
    fun aWrongHostOrWrongKeyNeverWinsAndItsSocketIsClosed() = runTest {
        val script = Script()
        script.ok(lan1, afterMs = 10, hostId = "host-b")
        script.ok(lan2, afterMs = 20, spki = "spki-other")
        script.ok(tunnel, afterMs = 10)

        val result = script.racer(this).race(pin, plan(lan1, lan2, tunnel))

        result as RaceResult.Won
        assertEquals(tunnel, result.route)
        assertEquals(
            listOf(RouteFailure.Reason.WrongHost("host-b"), RouteFailure.Reason.WrongHost("host-a")),
            result.failures.map { it.reason },
        )
        assertTrue(script.conns.filter { it.url != tunnel.url }.all { it.closed })
        assertTrue(script.conns.single { it.url == tunnel.url }.closed.not())
    }

    @Test
    fun aProbeThatOutlivesItsDeadlineFailsAsATimeout() = runTest {
        val script = Script()
        script.hang(lan1)

        val result = script.racer(this).race(pin, plan(lan1))

        assertEquals(RaceResult.NoRoute(listOf(RouteFailure(lan1, RouteFailure.Reason.Timeout))), result)
        assertEquals(3_000L, currentTime)
    }

    @Test
    fun everyRouteFailingIsNoRouteWithEachFailure() = runTest {
        val script = Script()
        script.fail(lan1, afterMs = 5)
        script.fail(tunnel, afterMs = 5)
        script.fail(relay, afterMs = 5)

        val result = script.racer(this).race(pin, plan(lan1, tunnel, relay))

        result as RaceResult.NoRoute
        assertEquals(setOf(lan1, tunnel, relay), result.failures.map { it.route }.toSet())
    }

    @Test
    fun noRoutesIsNoRouteAtOnce() = runTest {
        assertEquals(RaceResult.NoRoute(emptyList()), Script().racer(this).race(pin, emptyList()))
    }

    @Test
    fun aSecondWinnerAtTheSameInstantIsClosed() = runTest {
        val script = Script()
        script.ok(lan1, afterMs = 10)
        script.ok(lan2, afterMs = 10)

        val result = script.racer(this).race(pin, plan(lan1, lan2))

        result as RaceResult.Won
        assertEquals(lan1, result.route)
        assertTrue(script.conns.single { it.url == lan1.url }.closed.not())
        assertTrue(script.conns.single { it.url == lan2.url }.closed)
    }

    @Test
    fun withoutACredentialTheFirstRouteToAnswerAsThePinnedHostWins() = runTest {
        val script = Script()
        script.answered(lan1, afterMs = 10, hostId = "host-b")
        script.answered(lan2, afterMs = 20)
        script.hang(lan3)

        val result = script.racer(this).race(pin, plan(lan1, lan2, lan3))

        result as RaceResult.Won
        assertEquals(lan2, result.route)
        assertEquals(null, result.connection)
        assertEquals(listOf(RouteFailure.Reason.WrongHost("host-b")), result.failures.map { it.reason })
        assertTrue(lan3.url in script.cancelled, "the slower probe is cancelled")
    }
}
