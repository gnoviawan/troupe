package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import dev.usetroupe.android.feature.chat.transcript.TranscriptPlace
import kotlin.math.roundToInt

/**
 * The room of a lone picture in the transcript. The list holds the top of the row at its edge, so a
 * picture that gets its height there would push the line under it, which is the one being read. Plain
 * fields: they are written while the picture is composed, before the list is measured again.
 */
internal class PictureRoom {
    private var box: LayoutCoordinates? = null
    private var last: Any? = null

    /** The least height of the reason for a missing picture, in px: what it had while it loaded, when that is over the edge. */
    var least = 0
        private set

    val placed: Modifier = Modifier.onPlaced { box = it }

    /** The picture is about to be drawn at [aspect], [unknown] px high without one, or as its [reason]. */
    fun take(aspect: Float?, reason: Boolean, unknown: Int, place: TranscriptPlace?) {
        val now: Any = if (reason) Unit else aspect ?: unknown
        val before = last
        last = now
        if (before == null || before == now) return
        val box = box?.takeIf { it.isAttached } ?: return
        val height = when {
            reason -> box.size.height
            aspect == null -> unknown
            else -> (box.size.width / aspect).roundToInt()
        }
        val overEdge = place?.keepWhatIsUnder(box, height - box.size.height) == true
        least = if (reason && overEdge) height else 0
    }
}
