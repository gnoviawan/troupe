package dev.usetroupe.android.macrobenchmark

import androidx.benchmark.macro.CompilationMode
import androidx.benchmark.macro.FrameTimingMetric
import androidx.benchmark.macro.MacrobenchmarkScope
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.usetroupe.android.benchmark.Bench
import dev.usetroupe.android.benchmark.flingTranscript
import dev.usetroupe.android.benchmark.loadAllOlderPages
import dev.usetroupe.android.benchmark.openChat
import dev.usetroupe.android.benchmark.waitForShell
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Frame time in the three places the phone lags: opening a chat with a long transcript, flinging
 * through it, and paging older history in. `FrameTimingMetric` reports `frameDurationCpuMs` and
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

    private fun openLongChat(mode: CompilationMode) = frames(mode, setup = { freshShell() }) {
        openChat(Bench.LONG_CHAT, Bench.LONG_CHAT_READY)
    }

    private fun scrollLongChat(mode: CompilationMode) = frames(mode, setup = {
        freshShell()
        openChat(Bench.LONG_CHAT, Bench.LONG_CHAT_READY)
    }) {
        flingTranscript(times = 10, towardOlder = true)
        flingTranscript(times = 10, towardOlder = false)
    }

    private fun loadOlderPages(mode: CompilationMode) = frames(mode, setup = {
        freshShell()
        openChat(Bench.PAGED_CHAT, Bench.PAGED_CHAT_READY)
    }) {
        check(loadAllOlderPages()) { "The ${Bench.OLDER_PAGES} older pages never ran out." }
    }

    private fun frames(
        mode: CompilationMode,
        setup: MacrobenchmarkScope.() -> Unit,
        measure: MacrobenchmarkScope.() -> Unit,
    ) = rule.measureRepeated(
        packageName = Bench.PACKAGE,
        metrics = listOf(FrameTimingMetric()),
        compilationMode = mode,
        iterations = 5,
        setupBlock = setup,
        measureBlock = measure,
    )

    private fun MacrobenchmarkScope.freshShell() {
        killProcess()
        startActivityAndWait()
        waitForShell()
    }
}
