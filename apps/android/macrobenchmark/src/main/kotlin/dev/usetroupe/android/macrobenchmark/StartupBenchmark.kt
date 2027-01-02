package dev.usetroupe.android.macrobenchmark

import androidx.benchmark.macro.CompilationMode
import androidx.benchmark.macro.StartupMode
import androidx.benchmark.macro.StartupTimingMetric
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.usetroupe.android.benchmark.Bench
import dev.usetroupe.android.benchmark.waitForShell
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Cold start to the drawn shell (the benchmark host opens on the project's launcher). */
@RunWith(AndroidJUnit4::class)
class StartupBenchmark {
    @get:Rule
    val rule = MacrobenchmarkRule()

    @Test
    fun coldStartNone() = coldStart(Modes.none)

    @Test
    fun coldStartPartial() = coldStart(Modes.partial)

    private fun coldStart(mode: CompilationMode) = rule.measureRepeated(
        packageName = Bench.PACKAGE,
        metrics = listOf(StartupTimingMetric()),
        compilationMode = mode,
        startupMode = StartupMode.COLD,
        iterations = 10,
        setupBlock = { pressHome() },
    ) {
        startActivityAndWait()
        waitForShell()
    }
}
