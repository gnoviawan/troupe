package dev.usetroupe.android.hosts

import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** Telling a computer goodbye must not keep it on the phone. */
@OptIn(ExperimentalCoroutinesApi::class)
class CourtesyTest {
    @Test
    fun whatGoesWrongDoesNotStopTheCaller() = runTest {
        courtesy(3_000) { throw IOException("disk full") }
        courtesy(3_000) { awaitCancellation() }
        assertEquals(3_000L, currentTime)
    }

    @Test
    fun aCallerThatIsGoneStaysGone() = runTest {
        var wentOn = false
        val job = launch {
            courtesy(3_000) { awaitCancellation() }
            wentOn = true
        }
        testScheduler.runCurrent()
        job.cancel()
        job.join()
        assertFalse(wentOn)
    }
}
