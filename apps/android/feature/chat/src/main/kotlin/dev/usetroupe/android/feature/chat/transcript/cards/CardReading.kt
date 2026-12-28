package dev.usetroupe.android.feature.chat.transcript.cards

import android.os.SystemClock
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged

/**
 * Whether the reader is at work in a card, for the list the card is in. A list that follows its end
 * would else pull a card that grows under a finger, or a field the keyboard opens for, out from
 * under them.
 */
internal class CardReading(private val clock: () -> Long = SystemClock::uptimeMillis) {
    private var typedIn: Any? = null
    private var touchedAt = -TOUCH_MS
    private var wantsAnswer = false

    /** Whether a text field of a card has the keyboard. */
    val typing: Boolean get() = typedIn != null

    /** Whether the card on screen changes because of the reader. */
    val holds: Boolean get() = !wantsAnswer && (typing || clock() - touchedAt < TOUCH_MS)

    fun touched() {
        touchedAt = clock()
        wantsAnswer = false
    }

    /** A card sent a message: the reader now waits for the answer, which comes below the card. */
    fun sent() {
        wantsAnswer = true
    }

    fun focused(on: Boolean, by: Any) {
        if (on) {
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

/** Tells the list around a card that this text field has the keyboard. */
@Composable
internal fun Modifier.cardTyping(): Modifier {
    val reading = LocalCardReading.current
    val field = remember { Any() }
    DisposableEffect(reading) { onDispose { reading.focused(false, field) } }
    return onFocusChanged { reading.focused(it.isFocused, field) }
}
