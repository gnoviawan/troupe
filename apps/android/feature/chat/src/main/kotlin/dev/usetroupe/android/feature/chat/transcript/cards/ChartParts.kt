package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/** Which colour is which series. */
@Composable
internal fun Legend(names: List<Pair<String, Int>>) {
    val inks = seriesColors(TroupeTheme.colors)
    // The chart says its series itself.
    FlowRow(
        Modifier.fillMaxWidth().clearAndSetSemantics { },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        for ((name, ink) in names) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Swatch(inks[ink])
                Text(name, style = axisStyle(), color = cardInk().fore)
            }
        }
    }
}

@Composable
internal fun Swatch(ink: Color, modifier: Modifier = Modifier) {
    Box(modifier.size(8.dp).background(ink, SwatchShape))
}

private val SwatchShape = RoundedCornerShape(2.dp)

/** One value of a [ReadOut]: the colour and name of its series, if it has them. */
internal class ReadLine(val ink: Color?, val name: String, val value: String)

/** What the reader picked in a chart, over it. */
@Composable
internal fun ReadOut(title: String, lines: List<ReadLine>) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            // The chart's own words say the same.
            .clearAndSetSemantics { }
            .troupeShadow(TroupeTheme.shadows.md, TroupeRadii.MdShape, fill = colors.popover)
            .border(TroupeHairline.Regular, colors.border, TroupeRadii.MdShape)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (title.isNotEmpty()) Text(title, style = axisStyle().copy(fontWeight = FontWeight.Medium), color = colors.popoverForeground)
        for (line in lines) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                line.ink?.let { Swatch(it) }
                if (line.name.isNotEmpty()) Text(line.name, Modifier.weight(1f, fill = false), colors.mutedForeground, style = axisStyle())
                Text(line.value, style = axisStyle(), color = colors.popoverForeground)
            }
        }
    }
}

/** The title of an axis. */
@Composable
internal fun AxisTitle(words: String, modifier: Modifier = Modifier) {
    if (words.isNotEmpty()) Text(words, modifier, cardInk().quiet, style = axisStyle())
}

/**
 * A tap picks what is under it, and so does a finger that moves sideways, all the while it moves.
 * Every other drag stays the transcript's. [key] restarts it.
 */
internal fun Modifier.picksPoints(
    key: Any?,
    onTap: PointerInputScope.(Offset) -> Unit,
    onDrag: PointerInputScope.(Offset) -> Unit = {},
): Modifier = pointerInput(key) { detectTapGestures { onTap(it) } }
    .pointerInput(key) { detectHorizontalDragGestures(onDragStart = { onDrag(it) }) { change, _ -> onDrag(change.position) } }
