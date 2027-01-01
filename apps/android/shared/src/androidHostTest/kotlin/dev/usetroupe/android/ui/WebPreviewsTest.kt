package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.chat.transcript.media.MediaParts
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TestTimeSource
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

private const val FILM = "https://example.com/film.mp4"
private const val WHOLE_ONLY = "https://example.com/whole.mp4"

class WebPreviewsTest {
    private val time = TestTimeSource()
    private var online = true
    private val opened = mutableListOf<Pair<String, Boolean>>()
    private val web = object : WebMedia {
        override suspend fun <T : Any> read(url: String, most: Long, use: suspend (MediaSource) -> T?): T? = error("it reads $url whole")

        override suspend fun open(url: String, whole: Boolean, onLost: () -> Unit): MediaParts? {
            opened += url to whole
            if (!online) return null.also { onLost() }
            return Parts.takeIf { url != WHOLE_ONLY || whole }
        }
    }
    private val previews = WebPreviews(web, time)

    private object Parts : MediaParts {
        override val name = "film.mp4"
        override val size = 100L

        override suspend fun read(offset: Long, most: Int) = ByteArray(most)

        override suspend fun close() = Unit
    }

    @Test
    fun aFileThatComesOnlyAsAWholeIsNotFetched() = runTest {
        assertNull(previews.of(WHOLE_ONLY) { error("there is nothing to look at") })
        assertEquals(listOf(WHOLE_ONLY to false), opened)
    }

    @Test
    fun whatGaveNothingIsAskedAgainOnlyAfterAWhile() = runTest {
        repeat(3) { assertNull(previews.of(FILM) { null }) }
        assertEquals(1, opened.size)

        time += 10.minutes - 1.seconds
        assertNull(previews.of(FILM) { null })
        assertEquals(1, opened.size)

        time += 1.seconds
        val info = VideoInfo(null, 20_000)
        assertEquals(info, previews.of(FILM) { info })
        assertEquals(2, opened.size)
    }

    @Test
    fun aLostConnectionIsNoAnswer() = runTest {
        online = false
        assertNull(previews.of(FILM) { error("there is nothing to look at") })

        online = true
        val info = VideoInfo(null, 20_000)
        assertEquals(info, previews.of(FILM) { info })
    }

    @Test
    fun whatShowedSomethingCanBeAskedAgain() = runTest {
        val info = VideoInfo(null, 20_000)
        repeat(2) { assertEquals(info, previews.of(FILM) { info }) }
        assertEquals(2, opened.size)
    }
}
