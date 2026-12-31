package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import dev.usetroupe.android.core.model.platform.uptimeMillis

/**
 * Whether the reader is at work in a card, for the list the card is in. A list that follows its end
 * would else pull a card that grows under a finger, or a field the keyboard opens for, out from
 * under them.
 */
internal class CardReading(private val clock: () -> Long = ::uptimeMillis) {
    private var typedIn: Any? = null
    private var touchedAt = -TOUCH_MS
    private var wantsAnswer = false
    private var sentLateAt = -TOUCH_MS

    /** Grows with everything the reader does in a card, so what comes of it later can tell whether they went on. */
    var acts = 0
        private set

    /** Whether a text field of a card has the keyboard. */
    val typing: Boolean get() = typedIn != null

    /** Whether the card on screen changes because of the reader. */
    val holds: Boolean get() = !wantsAnswer && (typing || clock() - touchedAt < TOUCH_MS)

    /** Whether a message that just went out leaves the list where it is: a tool sent it while the reader typed in a card. */
    val staysForMessage: Boolean get() = typing && !wantsAnswer && clock() - sentLateAt < TOUCH_MS

    fun touched() {
        acts++
        touchedAt = clock()
        wantsAnswer = false
    }

    /**
     * A card sent a message, because of what the reader did when [acts] was [since]. They now wait for the
     * answer, which comes below the card, unless they went on in a card while a tool was still at work.
     */
    fun sent(since: Int) {
        if (since == acts) wantsAnswer = true else sentLateAt = clock()
    }

    fun focused(on: Boolean, by: Any) {
        if (on) {
            acts++
            typedIn = by
            wantsAnswer = false
        } else if (typedIn === by) {
            typedIn = null
        }
    }

    private companion object {
        /** Long enough for a changed card's page to open and be laid out. */
        const val TOUCH_MS = 1_000L
    }
}

internal val LocalCardReading = staticCompositionLocalOf { CardReading() }

/** Tells the list around a card that this text field has the keyboard. A tap counts too: a field that kept the focus gets no other word of it. */
@Composable
internal fun Modifier.cardTyping(): Modifier {
    val reading = LocalCardReading.current
    val field = remember { Any() }
    DisposableEffect(reading) { onDispose { reading.focused(false, field) } }
    return onFocusChanged { reading.focused(it.isFocused, field) }.pointerInput(reading) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            if (waitForUpOrCancellation(PointerEventPass.Initial) != null) reading.touched()
        }
    }
}
