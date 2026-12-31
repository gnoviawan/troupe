package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeTheme

/** Whether a `Celebration` in [value] has what it waits for. */
internal fun celebrates(value: CardValue?): Boolean = when (value) {
    is CardElement -> (value.name == "Celebration" && value.on("when")) || value.props.values.any(::celebrates)
    is CardValue.Items -> value.items.any(::celebrates)
    else -> false
}

private const val PIECES = 24
private const val FLIGHT_MS = 1500

/**
 * Confetti over the card, once, when a `Celebration` comes true under the reader's hand. A card
 * that opens with it already true stays quiet. Without motion there is none.
 */
@Composable
internal fun Confetti(card: CardState, celebrating: Boolean, modifier: Modifier = Modifier) {
    val still = TroupeTheme.reducedMotion
    val flight = remember(card) { Animatable(1f) }
    LaunchedEffect(card, celebrating) {
        val now = celebrating && !card.celebrated && card.view.touched
        card.celebrated = celebrating
        if (now && !still) {
            flight.snapTo(0f)
            flight.animateTo(1f, tween(FLIGHT_MS, easing = LinearEasing))
        }
    }
    if (flight.value >= 1f) return
    val inks = seriesColors(TroupeTheme.colors)
    Canvas(modifier) {
        val from = Offset(size.width / 2, size.height / 2)
        repeat(PIECES) { n ->
            // Up and out, then falling as it fades; every number follows from the piece's own.
            val at = ((flight.value * FLIGHT_MS - n % 4 * 40) / (FLIGHT_MS - 160)).coerceIn(0f, 1f)
            val side = (n - (PIECES - 1) / 2f) / (PIECES / 2f) * 150
            val high = 60 + n * 37 % 100
            val x = side * (1 - (1 - at) * (1 - at))
            val y = -high * 4 * at * (1 - at) + at * at * 60
            val center = from + Offset(x.dp.toPx(), y.dp.toPx())
            val piece = if (n % 3 == 0) Size(6.dp.toPx(), 10.dp.toPx()) else Size(7.dp.toPx(), 7.dp.toPx())
            rotate(degrees = at * 360 * if (n % 2 == 0) 1 else -1, pivot = center) {
                drawRect(
                    inks[n % inks.size],
                    topLeft = center - Offset(piece.width / 2, piece.height / 2),
                    size = piece,
                    alpha = ((1 - at) / 0.4f).coerceIn(0f, 1f),
                )
            }
        }
    }
}
