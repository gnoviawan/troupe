package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.PendingAttachment
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PicksTest {
    private val photo = PendingAttachment.Image("p1", "shot.jpg", "image/jpeg", "aGk=")
    private val said = mutableListOf<AssistEvent>()
    private val first get() = (said.first() as AssistEvent.Adding).pick

    @Test
    fun `a pick says at once that it comes, and then what it is`() = runTest {
        val cloud = CompletableDeferred<AssistEvent>()
        Picks(this, said::add).add { cloud.await() }
        assertEquals(1, said.size)
        cloud.complete(AssistEvent.Attach(photo))
        runCurrent()
        assertEquals(listOf(AssistEvent.Adding(first), AssistEvent.Attach(photo, pick = first)), said)
    }

    @Test
    fun `a photo that does not come within a minute is given up`() = runTest {
        var cancelled = false
        Picks(this, said::add).add {
            try {
                awaitCancellation()
            } finally {
                cancelled = true
            }
        }
        advanceTimeBy(59_999)
        assertEquals(1, said.size)
        advanceTimeBy(2)
        assertTrue(cancelled)
        assertEquals(AssistEvent.Refused(TOO_SLOW, pick = first), said.last())
    }

    @Test
    fun `nobody waits once the page is gone`() = runTest {
        val page = launch { awaitCancellation() }
        val scope = CoroutineScope(coroutineContext + page)
        Picks(scope, said::add).add { awaitCancellation() }
        page.cancelAndJoin()
        assertEquals(listOf(AssistEvent.Adding(first), AssistEvent.StopAdding(first)), said)
    }
}
