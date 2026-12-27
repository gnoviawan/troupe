package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutModifier
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.ceil

/** The most a card over the input shows of the part that scrolls. */
internal val CardBodyMax = 264.dp

/** A height every layout can be given: an endless one would overflow the sums below. */
internal const val MAX_ROOM = 1 shl 15

/**
 * The one build of a card over the input: [title], [note], [body], which is the only part that
 * scrolls, [more] when the body does not fit, then [buttons]. When height is short the body shrinks,
 * then the note is left out, then the body, the title and [more], in that order. The buttons stay.
 */
@Composable
internal fun DecisionCard(
    tag: String,
    buttons: @Composable () -> Unit,
    bodyMax: Dp = CardBodyMax,
    title: @Composable () -> Unit = {},
    note: @Composable () -> Unit = {},
    more: @Composable () -> Unit = {},
    body: @Composable () -> Unit,
) {
    Layout(
        contents = listOf(title, note, body, more, buttons),
        modifier = Modifier
            .fillMaxWidth()
            .testTag(tag)
            .decisionChrome()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(14.dp),
        measurePolicy = remember(bodyMax) { DecisionCardPolicy(bodyMax) },
    )
}

private class DecisionCardPolicy(private val bodyMax: Dp) : MultiContentMeasurePolicy {
    private val Density.titleGap get() = 10.dp.roundToPx()
    private val Density.buttonGap get() = 12.dp.roundToPx()

    /** A line of text in its well. */
    private val Density.leastBody get() = lineOf(TextStyle(fontSize = 14.sp, lineHeight = 20.sp)) + 20.dp.roundToPx()

    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val width = constraints.maxWidth
        fun Measurable.upTo(height: Int) = measure(Constraints(maxWidth = width, maxHeight = height.coerceAtLeast(0)))
        val (titles, notes, bodies, mores, buttons) = measurables
        val body = bodies.single()
        val room = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        val answers = buttons.single().upTo(room)
        var left = room - answers.height - buttonGap

        val title = titles.firstOrNull()?.upTo(MAX_ROOM)?.takeIf { it.height + titleGap + leastBody <= left }
        val top = if (title == null) 0 else titleGap
        left -= (title?.height ?: 0) + top
        val cut = mores.isNotEmpty() && body.maxIntrinsicHeight(width) > minOf(bodyMax.roundToPx(), left)
        // Tall enough to tap, so it needs no gap of its own above the buttons.
        val more = if (cut) mores.single().upTo(MAX_ROOM).takeIf { it.height - buttonGap <= left } else null
        if (more != null) left -= more.height - buttonGap
        val note = if (title == null) null else notes.firstOrNull()?.upTo(MAX_ROOM)?.takeIf { it.height + leastBody <= left }
        left -= note?.height ?: 0
        // Less than a line says nothing: [more] opens all of it.
        val text = body.upTo(if (more != null && left < leastBody) 0 else minOf(bodyMax.roundToPx(), left))

        val bottom = more?.height ?: buttonGap
        val height = (title?.height ?: 0) + (note?.height ?: 0) + top + text.height + bottom + answers.height
        return layout(width, height) {
            var y = 0
            title?.placeRelative(0, y)
            y += title?.height ?: 0
            note?.placeRelative(0, y)
            y += (note?.height ?: 0) + top
            text.placeRelative(0, y)
            y += text.height
            more?.placeRelative(0, y)
            answers.placeRelative(0, y + bottom)
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<List<IntrinsicMeasurable>>, width: Int): Int =
        measurables.last().single().minIntrinsicHeight(width) + buttonGap + leastBody
}

/**
 * The buttons of a card, on one row while every label fits whole, the first one a little wider;
 * else they wrap.
 */
@Composable
internal fun DecisionButtons(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Layout(content, modifier.fillMaxWidth()) { buttons, constraints ->
        val gap = 8.dp.roundToPx()
        val wide = constraints.maxWidth
        val needs = buttons.map { it.maxIntrinsicWidth(Constraints.Infinity).coerceAtMost(wide) }
        val rows = mutableListOf<MutableList<Int>>()
        needs.indices.forEach { i ->
            val row = rows.lastOrNull()
            if (row != null && row.sumOf { needs[it] + gap } + needs[i] <= wide) row += i else rows += mutableListOf(i)
        }
        val placed = rows.map { row ->
            val room = wide - gap * (row.size - 1)
            val shares = row.map { if (it == 0) 1.3f else 1f }
            val even = shares.map { (room * it / shares.sum()).toInt() }
            val spare = (room - row.sumOf { needs[it] }) / row.size
            val fits = row.indices.all { even[it] >= needs[row[it]] }
            row.mapIndexed { n, i -> buttons[i].measure(Constraints.fixedWidth(if (fits) even[n] else needs[i] + spare)) }
        }
        val heights = placed.map { row -> row.maxOf { it.height } }
        layout(wide, heights.sum() + gap * (rows.size - 1).coerceAtLeast(0)) {
            var y = 0
            placed.forEachIndexed { r, row ->
                var x = 0
                row.forEach {
                    it.placeRelative(x, y)
                    x += it.width + gap
                }
                y += heights[r] + gap
            }
        }
    }
}

/** The part of a card that scrolls, with a soft lower edge while there is more below. */
@Composable
internal fun Modifier.cardScroll(state: ScrollState = rememberScrollState()): Modifier =
    graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
        .drawWithContent {
            drawContent()
            if (state.canScrollForward) {
                val fade = minOf(34.dp.toPx(), size.height / 2)
                drawRect(
                    Brush.verticalGradient(listOf(Color.Black, Color.Transparent), startY = size.height - fade, endY = size.height),
                    blendMode = BlendMode.DstIn,
                )
            }
        }
        .verticalScroll(state)

/**
 * How low this part can go when a column asks its children for their least height ([dp] plus one
 * line of [text]): it scrolls, or its height is known. Without this a scrolling part asks for all of it.
 */
internal fun Modifier.leastHeight(dp: Dp = 0.dp, text: TextStyle? = null): Modifier = this then LeastHeight(dp, text)

private data class LeastHeight(val dp: Dp, val text: TextStyle?) : LayoutModifier {
    override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
        val placeable = measurable.measure(constraints)
        return layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurable: IntrinsicMeasurable, width: Int): Int =
        dp.roundToPx() + (text?.let { lineOf(it) } ?: 0)
}

/**
 * The height of one line of [style]. Large text grows small letters more than big ones, and a line grows
 * with its letters, so its `sp` on its own comes out too low.
 */
internal fun Density.lineOf(style: TextStyle): Int = ceil(style.fontSize.toPx() * (style.lineHeight.value / style.fontSize.value)).toInt()
