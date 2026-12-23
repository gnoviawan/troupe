package dev.usetroupe.android.macrobenchmark

import android.os.SystemClock
import androidx.benchmark.macro.CompilationMode
import androidx.benchmark.macro.FrameTimingMetric
import androidx.benchmark.macro.MacrobenchmarkScope
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.usetroupe.android.benchmark.Bench
import dev.usetroupe.android.benchmark.animations
import dev.usetroupe.android.benchmark.backToHome
import dev.usetroupe.android.benchmark.flingTranscript
import dev.usetroupe.android.benchmark.loadAllOlderPages
import dev.usetroupe.android.benchmark.openChat
import dev.usetroupe.android.benchmark.startFresh
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Frame time in the places the phone lags: opening a chat with a long transcript, flinging through
 * it, paging older history in, and the slides into and out of it. `FrameTimingMetric` reports `frameDurationCpuMs` and
 * `frameOverrunMs` (P50/P90/P95/P99) for the measured block only; setup frames are not counted.
 * Each iteration starts a fresh process, so the domain's open-chat state never carries over.
 */
@RunWith(AndroidJUnit4::class)
class ChatBenchmark {
    @get:Rule
    val rule = MacrobenchmarkRule()

    @Test
    fun openLongChatNone() = openLongChat(Modes.none)

    @Test
    fun openLongChatPartial() = openLongChat(Modes.partial)

    @Test
    fun scrollLongChatNone() = scrollLongChat(Modes.none)

    @Test
    fun scrollLongChatPartial() = scrollLongChat(Modes.partial)

    @Test
    fun loadOlderPagesNone() = loadOlderPages(Modes.none)

    @Test
    fun loadOlderPagesPartial() = loadOlderPages(Modes.partial)

    /** The first open of the long chat with animations on: the page slides in while it loads. */
    @Test
    fun slideOpenLongChatPartial() = withAnimations {
        frames(Modes.partial, iterations = 8, setup = { startFresh() }) {
            openChat(Bench.LONG_CHAT, Bench.LONG_CHAT_READY)
            SystemClock.sleep(SLIDE_SETTLE_MS)
        }
    }

    /** Back from the long chat with animations on: Home is drawn again under the leaving page. */
    @Test
    fun slideBackFromLongChatPartial() = withAnimations {
        frames(Modes.partial, iterations = 8, setup = {
            startFresh()
            openChat(Bench.LONG_CHAT, Bench.LONG_CHAT_READY)
            SystemClock.sleep(OPEN_SETTLE_MS)
        }) {
            backToHome()
            SystemClock.sleep(SLIDE_SETTLE_MS)
        }
    }

    private fun withAnimations(journey: () -> Unit) {
        animations(on = true)
        try {
            journey()
        } finally {
            animations(on = false)
        }
    }

    // The reply text shows before the turn's completion folds in, and that fold draws the open's
    // heaviest frames (300 ms and up on the emulator). Without the settle, whether they land in the
    // trace is a race: an iteration's P90 came out at either about 140 ms or about 340 ms.
    // 15 iterations, not five: an open draws about seven frames, so the gate's P90 needs the extra
    // frames to stop resting on a few, and this is the cheapest journey to repeat.
    private fun openLongChat(mode: CompilationMode) = frames(mode, iterations = 15, setup = { startFresh() }) {
        openChat(Bench.LONG_CHAT, Bench.LONG_CHAT_READY)
        device.waitForIdle()
        SystemClock.sleep(OPEN_SETTLE_MS)
    }

    private fun scrollLongChat(mode: CompilationMode) = frames(mode, setup = {
        startFresh()
        openChat(Bench.LONG_CHAT, Bench.LONG_CHAT_READY)
    }) {
        flingTranscript(times = 10, towardOlder = true)
        flingTranscript(times = 10, towardOlder = false)
    }

    // Five iterations like the other journeys, so the gate compares like with like. Each one
    // scrolls through about four pages of history.
    private fun loadOlderPages(mode: CompilationMode) = frames(mode, iterations = 5, setup = {
        startFresh()
        openChat(Bench.PAGED_CHAT, Bench.PAGED_CHAT_READY)
    }) {
        loadAllOlderPages(required = true)
    }

    private fun frames(
        mode: CompilationMode,
        setup: MacrobenchmarkScope.() -> Unit,
        iterations: Int = 5,
        measure: MacrobenchmarkScope.() -> Unit,
    ) = rule.measureRepeated(
        packageName = Bench.PACKAGE,
        metrics = listOf(FrameTimingMetric()),
        compilationMode = mode,
        iterations = iterations,
        setupBlock = setup,
        measureBlock = measure,
    )

    private companion object {
        const val OPEN_SETTLE_MS = 1_500L
        const val SLIDE_SETTLE_MS = 1_000L
    }
}
