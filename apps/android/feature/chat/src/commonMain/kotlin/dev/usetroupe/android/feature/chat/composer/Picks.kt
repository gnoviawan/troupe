package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.model.platform.randomUuid
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** How long a pick may take to come out of a cloud. */
private val MOST_WAIT = 60.seconds

/**
 * Files that were picked and may be a while on their way, each with an id of its own. The composer shows that it
 * waits for one and takes only what it waits for. [scope] is the page's: when that goes, nobody waits any more.
 */
internal class Picks(private val scope: CoroutineScope, private val onAssist: (AssistEvent) -> Unit) {
    /** [fetch] ends with [AssistEvent.Attach] or [AssistEvent.Refused], and is cancelled when it takes too long. */
    fun add(fetch: suspend () -> AssistEvent) {
        val pick = randomUuid()
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            onAssist(AssistEvent.Adding(pick))
            var end: AssistEvent = AssistEvent.Left(pick)
            try {
                end = when (val got = withTimeoutOrNull(MOST_WAIT) { fetch() } ?: AssistEvent.Refused(TOO_SLOW)) {
                    is AssistEvent.Attach -> got.copy(pick = pick)
                    is AssistEvent.Refused -> got.copy(pick = pick)
                    else -> end
                }
            } finally {
                onAssist(end)
            }
        }
    }
}

internal const val TOO_SLOW = "That file took too long to arrive. Check your connection and try again."

/** For a pick whose draft was left before it came. */
const val PICK_LEFT = "The file you picked had not arrived yet, so it was not added."
