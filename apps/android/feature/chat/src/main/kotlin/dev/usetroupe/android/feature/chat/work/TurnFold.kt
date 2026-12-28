package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.setValue

/**
 * Whether a turn shows its steps when the reader has not said. A live turn does. An ended one folds
 * to its reply, whatever failed on the way; one that ended without a reply (an error, a stop) has
 * only its steps to show, so it stays open while it is the latest.
 */
fun turnOpensItself(turn: TurnActivityItem, parentTurn: ParentTurn): Boolean =
    turn.active || (!turn.hasFinalResponse && parentTurn != ParentTurn.Superseded)

/**
 * One turn's fold: what the turn does by itself ([turnOpensItself]), over that what the reader
 * chose. A turn that would fold or change its steps while the reader is scrolled up in it
 * waits until they are back at the live edge: the rows they read are the ones that would go, so no
 * scroll position could keep them in place.
 */
@Stable
internal class TurnFold(choice: Boolean? = null) {
    /** The reader's own fold, only where it differs from what the turn does by itself. */
    private var choice by mutableStateOf(choice)
    private var held by mutableStateOf(false)
    private var active = false
    private var opensItself = false

    /** A failed step reads as it did while the turn ran: a row, not yet the card with its output. */
    var asLive = false
        private set

    /** An open turn that waits for an answer has no "Working" row. Under a reader who scrolled up it neither leaves nor comes, also not when the turn ends. */
    var headed = true
        private set

    val open: Boolean get() = choice ?: (opensItself || held)

    /** Takes the turn's newest state. [atLiveEdge] is only read when the answer matters. */
    fun update(active: Boolean, opensItself: Boolean, waiting: Boolean = false, atLiveEdge: () -> Boolean) {
        val shown = !(active && waiting)
        if (headed != shown && atLiveEdge()) headed = shown
        val ended = (this.active && !active) || (this.opensItself && !opensItself)
        held = !active && (ended || held) && !atLiveEdge()
        asLive = active || (held && asLive)
        this.active = active
        this.opensItself = opensItself
    }

    fun toggle() {
        val next = !open
        held = false
        choice = next.takeIf { it != opensItself }
    }

    companion object {
        val Saver: Saver<TurnFold, Int> = Saver(
            save = { fold -> when (fold.choice) { null -> 0; true -> 1; false -> 2 } },
            restore = { TurnFold(when (it) { 1 -> true; 2 -> false; else -> null }) },
        )
    }
}

/** Which of a turn's or a run's steps show: the newest [limit], under "Show earlier" for the rest. */
@Stable
internal class StepWindow(limit: Int = TURN_STEP_WINDOW) {
    var limit by mutableIntStateOf(limit)
        private set
    private var hidden = Int.MAX_VALUE

    fun showEarlier() {
        limit += TURN_STEP_PAGE
        // Steps held back under a reader who scrolled up count too, or the tap would show nothing.
        if (hidden != Int.MAX_VALUE) hidden = (hidden - TURN_STEP_PAGE).coerceAtLeast(0)
    }

    /**
     * How many of the oldest steps "Show earlier" stands for. New steps push the oldest shown one
     * out only while the list follows them; under a reader who scrolled up, that would move every row.
     */
    fun hiddenSteps(count: Int, following: Boolean): Int {
        val target = (count - limit).coerceAtLeast(0)
        hidden = if (following) target else minOf(target, hidden)
        return hidden
    }

    companion object {
        val Saver: Saver<StepWindow, Int> = Saver(save = { it.limit }, restore = { StepWindow(it) })
    }
}
