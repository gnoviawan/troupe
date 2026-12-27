package dev.usetroupe.android.core.cards

import kotlin.test.Test
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.seconds
import kotlin.time.measureTime

class OpeningTimeTest {
    /** Not a bar for speed: the number is for the reader of the run, and the limit only finds a hang. */
    @Test
    fun the_largest_sample_opens_in_time() {
        val program = readFixture("samples/drivetrain.oui")
        val times = List(200) { measureTime { assertNotNull(CardPage.open(program, "card").root) } }
        val sorted = times.drop(100).sorted()
        println("[cards] opens ${program.length} characters on $platformName: first ${times[0]}, then ${sorted[50]} (middle), ${sorted[95]} (95 of 100)")
        assertTrue(times.max() < 10.seconds, "took ${times.max()}")
    }
}
