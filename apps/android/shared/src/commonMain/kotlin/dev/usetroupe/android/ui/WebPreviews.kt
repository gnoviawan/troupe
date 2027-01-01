package dev.usetroupe.android.ui

import androidx.collection.LruCache
import dev.usetroupe.android.feature.chat.transcript.media.MediaParts
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import kotlin.time.Duration.Companion.minutes
import kotlin.time.TimeMark
import kotlin.time.TimeSource

/** Every time its message comes into view would ask again. */
private val PAUSE = 10.minutes

/**
 * What a video or a sound on the web shows before anyone tapped it. So a file that comes only as a whole is not
 * fetched for this, and an address that gave nothing is left alone for a while. A lost connection is not its answer.
 */
class WebPreviews(private val web: WebMedia, private val time: TimeSource = TimeSource.Monotonic) {
    private val empty = LruCache<String, TimeMark>(200)

    /** [look] has to close the parts. */
    suspend fun of(url: String, look: suspend (MediaParts) -> VideoInfo?): VideoInfo? {
        val last = empty.get(url)
        if (last != null && last.elapsedNow() < PAUSE) return null
        var lost = false
        val seen = web.open(url, whole = false, onLost = { lost = true })?.let { look(it) }
        if (seen == null && !lost) empty.put(url, time.markNow())
        return seen
    }
}
