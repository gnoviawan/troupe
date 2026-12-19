package dev.usetroupe.android.baselineprofile

import androidx.benchmark.macro.junit4.BaselineProfileRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.usetroupe.android.benchmark.Bench
import dev.usetroupe.android.benchmark.flingTranscript
import dev.usetroupe.android.benchmark.loadAllOlderPages
import dev.usetroupe.android.benchmark.openChat
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The journeys the profile covers: app start, opening the long chat, scrolling it, and paging the
 * older history of another chat. The output (`*-baseline-prof.txt`) is committed as
 * `app/src/main/generated/baselineProfiles/baseline-prof.txt`.
 */
@RunWith(AndroidJUnit4::class)
class BaselineProfileGenerator {
    @get:Rule
    val rule = BaselineProfileRule()

    @Test
    fun generate() = rule.collect(packageName = Bench.PACKAGE, maxIterations = 8, stableIterations = 3) {
        pressHome()
        startActivityAndWait()
        openChat(Bench.LONG_CHAT, Bench.LONG_CHAT_READY)
        flingTranscript(times = 8, towardOlder = true)
        flingTranscript(times = 8, towardOlder = false)
        openChat(Bench.PAGED_CHAT, Bench.PAGED_CHAT_READY)
        loadAllOlderPages(required = false)
    }
}
