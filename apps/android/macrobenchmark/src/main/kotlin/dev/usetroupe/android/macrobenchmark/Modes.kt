package dev.usetroupe.android.macrobenchmark

import androidx.benchmark.macro.BaselineProfileMode
import androidx.benchmark.macro.CompilationMode

/**
 * Every benchmark runs twice: with nothing precompiled (what a fresh sideload gets before ART's
 * background dexopt) and with the committed baseline profile, which must be in the APK.
 */
object Modes {
    val none: CompilationMode get() = CompilationMode.None()
    val partial: CompilationMode get() = CompilationMode.Partial(baselineProfileMode = BaselineProfileMode.Require)
}
