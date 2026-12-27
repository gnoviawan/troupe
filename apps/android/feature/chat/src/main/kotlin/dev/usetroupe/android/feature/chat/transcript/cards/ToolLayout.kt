package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/** Boxes, lines and columns of the tool list. */
internal val ToolLayout: Map<String, CardDrawing> = drawings {
    draw("Card") { Card(it) }
    draw("Col") { Lines(it, 8.dp) }
    draw("Divider") { Box(Modifier.fillMaxWidth().height(TroupeHairline.Regular).background(TroupeTheme.colors.border)) }
    draw("Spacer") { Spacer(Modifier) }
}

@Composable
private fun CardScope.Card(element: CardElement) {
    val colors = TroupeTheme.colors
    if (element.text("variant") == "soft") {
        val fill = colors.muted.copy(alpha = 0.4f)
        Lines(element, 12.dp, Modifier.fillMaxWidth().background(fill, TroupeRadii.LgShape).padding(element.space("padding") ?: 12.dp))
    } else {
        Lines(
            element,
            12.dp,
            Modifier
                .fillMaxWidth()
                .background(colors.card, TroupeRadii.XlShape)
                .border(TroupeHairline.Regular, colors.border, TroupeRadii.XlShape)
                .padding(element.space("padding") ?: 16.dp),
        )
    }
}

/** The children of [element] one above the other: controls at their own width, the rest across the card. */
@Composable
internal fun CardScope.Lines(element: CardElement, gap: Dp, modifier: Modifier = Modifier) {
    val align = element.text("align")
    Column(
        modifier,
        verticalArrangement = Arrangement.spacedBy(element.space("gap") ?: gap),
        horizontalAlignment = when (align) {
            "center" -> Alignment.CenterHorizontally
            "end" -> Alignment.End
            else -> Alignment.Start
        },
    ) {
        element.children.forEachIndexed { n, child ->
            key(n) {
                val across = align == "stretch" || (align.isEmpty() && !hugs(child))
                if (across) {
                    Box(Modifier.fillMaxWidth(), propagateMinConstraints = true) { Draw(child, n) }
                } else {
                    Draw(child, n)
                }
            }
        }
    }
}
