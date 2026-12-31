package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import kotlin.math.roundToInt

/** The parts of the composer card. Each holds at most one thing. */
internal class ComposerCardParts(
    /** The first rows, in the line too: a notice, the edit label, a launch banner. */
    val band: @Composable () -> Unit,
    /** Open only: where a new chat goes. */
    val context: @Composable () -> Unit,
    /** Open only: the picked photos and files. */
    val files: @Composable () -> Unit,
    /** Open only: why the last pick is not one of them. */
    val refusal: @Composable () -> Unit,
    /** The draft. */
    val text: @Composable () -> Unit,
    /** Under the text: why dictation stopped. */
    val note: @Composable () -> Unit,
    /** The tools, left to right. `+`, or × while dictating. */
    val add: @Composable () -> Unit,
    /** How many files the draft has, for when [files] is not on the screen. */
    val count: @Composable () -> Unit,
    /** In the place of [count], for when [refusal] is not on the screen. The last one is the shortest, for a narrow line. */
    val refused: @Composable () -> Unit,
    /** Open only: the model and the mode, or the waveform. */
    val chips: @Composable () -> Unit,
    /** Left of the microphone: Steer or Stop, when Send has the last place. */
    val more: @Composable () -> Unit,
    val microphone: @Composable () -> Unit,
    /** Send, Stop or Use, at the end. */
    val send: @Composable () -> Unit,
)

/**
 * The composer card between its one line and open, at [progress]. The tools row is the last row in
 * both, so what is in it stays under the finger: `+` never moves, and the microphone only makes room
 * for Send, when Send is not there yet ([sendInLine] is false). The draft's line rises from beside `+`
 * to a row of its own.
 *
 * On a short screen the context and the files leave first, then the refusal, then the draft scrolls down to one line, and
 * with no room for the draft and the tools under each other the open card is the line. The band gives way
 * inside then, down to its least height, and leaves last.
 */
@Composable
internal fun ComposerCardLayout(parts: ComposerCardParts, style: TextStyle, progress: () -> Float, sendInLine: Boolean, modifier: Modifier = Modifier) {
    Layout(
        contents = listOf(
            parts.band, parts.context, parts.files, parts.text, parts.note,
            parts.add, parts.chips, parts.more, parts.microphone, parts.send, parts.count, parts.refusal, parts.refused,
        ),
        modifier = modifier,
        measurePolicy = CardPolicy(style, progress, sendInLine),
    )
}

/**
 * Null when this cannot go as low as [height]. It is measured then too: a part that is only asked for its
 * least height keeps asking for a layout after its words change, and the screen stands still.
 */
internal fun Measurable.measureIfItFits(width: Int, height: Int): Placeable? {
    val fits = minIntrinsicHeight(width) <= height
    return measure(Constraints(maxWidth = width, maxHeight = height.coerceAtLeast(0))).takeIf { fits }
}

private class CardPolicy(private val style: TextStyle, private val progress: () -> Float, private val sendInLine: Boolean) : MultiContentMeasurePolicy {
    private val Density.line get() = lineOf(style)

    /** The line's height, and the tools row's. It grows with the text size. */
    private val Density.row get() = maxOf(52.dp.roundToPx(), line + 28.dp.roundToPx())

    /** Over the draft of an open card. */
    private val Density.top get() = 13.dp.roundToPx()

    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val width = constraints.maxWidth
        val full = Constraints(maxWidth = width)
        val (bands, contexts, files, texts, notes) = measurables
        val (adds, chips, mores, microphones, sends) = measurables.drop(5)
        val (counts, refusals, refused) = measurables.drop(COUNT)

        val room = constraints.maxHeight.coerceAtMost(MAX_ROOM) - row
        val forBand = room - (notes.firstOrNull()?.minIntrinsicHeight(width) ?: 0)
        val band = bands.firstOrNull()?.measureIfItFits(width, forBand)
        val note = notes.firstOrNull()?.measure(Constraints(maxWidth = width, maxHeight = (room - (band?.height ?: 0)).coerceAtLeast(0)))
        val fixed = (band?.height ?: 0) + (note?.height ?: 0) + row
        var spare = room + row - fixed - top - line
        val opens = spare >= 0
        val p = if (opens) progress() else 0f

        fun Placeable.orNothing() = takeIf { it.height <= spare }?.also { spare -= it.height }
        val refusal = refusals.firstOrNull()?.measure(full)?.orNothing()
        val file = files.firstOrNull()?.measure(full)?.orNothing()
        val context = contexts.firstOrNull()?.measure(full)?.orNothing()

        val edge = 6.dp.roundToPx()
        val gap = 2.dp.roundToPx()
        val inset = 20.dp.roundToPx()
        val add = adds.single().measure(Constraints())
        val send = sends.firstOrNull()?.measure(Constraints())
        val microphone = microphones.firstOrNull()?.measure(Constraints())
        val more = mores.firstOrNull()?.measure(Constraints())
        val slot = (((send?.width ?: 40.dp.roundToPx()) + gap) * if (sendInLine) 1f else p).roundToInt()
        val microphoneX = width - edge - slot - (microphone?.width ?: -gap)
        val moreX = microphoneX - if (more == null) 0 else more.width + gap
        val tools = edge + add.width + gap
        val unsaid = refused.takeIf { refusal == null && progress() > 0f }.orEmpty()
        val left = (moreX - gap - tools).coerceAtLeast(0)
        val whole = unsaid.dropLast(1).firstOrNull()?.measure(Constraints())?.takeIf { it.width <= left - LEAST_BESIDE.roundToPx() }
        val brief = (unsaid.lastOrNull() ?: counts.firstOrNull())?.measure(Constraints(maxWidth = left))
        val count = whole ?: brief
        // The strip and the count say the same, so one takes over from the other.
        val counted = if (file == null || unsaid.isNotEmpty() || p == 0f) 1f else 1f - p
        val chipX = tools + if ((file == null || unsaid.isNotEmpty()) && count != null) count.width + gap else 0
        val chip = if (p == 0f) null else chips.firstOrNull()?.measure(Constraints(maxWidth = (moreX - gap - chipX).coerceAtLeast(0)))

        // Two wraps, not one for each frame: beside the tools in the line, the card's width in every other state.
        val lineX = edge + add.width + 6.dp.roundToPx() + (count?.width ?: 0)
        val beside = (moreX - edge - lineX).coerceAtLeast(0)
        val wide = width - 2 * inset
        val textWidth = if (p == 0f) beside else wide
        val most = line + spare.coerceAtLeast(0)
        val tall = if (p == 0f) line else lerp(line, texts.single().maxIntrinsicHeight(wide).coerceIn(line, most), p)
        val text = texts.single().measure(Constraints(minWidth = textWidth, maxWidth = textWidth, maxHeight = tall))

        val over = (context?.height ?: 0) + (file?.height ?: 0) + (refusal?.height ?: 0) + top
        val height = fixed + (p * (over + text.height)).roundToInt()
        return layout(width, height) {
            val start = band?.height ?: 0
            band?.placeRelative(0, 0)
            if (p > 0f) {
                context?.placeRelative(0, start)
                file?.placeRelative(0, start + (context?.height ?: 0))
                refusal?.placeRelative(0, start + over - top - refusal.height)
            }
            val textX = lerp(lineX, inset, p)
            val textY = start + lerp((row - text.height) / 2, over, p)
            if (p == 0f || p == 1f) {
                text.placeRelative(textX, textY)
            } else {
                val seen = lerp(beside, wide, p)
                text.placeRelativeWithLayer(textX, textY) {
                    clip = true
                    shape = StartOf(seen)
                }
            }
            note?.placeRelative(0, height - row - note.height)

            val middle = height - row / 2
            fun Placeable.tool(x: Int) = placeRelative(x, middle - this.height / 2)
            add.tool(edge)
            chip?.tool(chipX)
            if (count != null && counted > 0f) count.placeRelativeWithLayer(tools + 4.dp.roundToPx(), middle - count.height / 2) { alpha = counted }
            more?.tool(moreX)
            microphone?.tool(microphoneX)
            if (sendInLine || p > 0f) send?.tool(width - edge - send.width)
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<List<IntrinsicMeasurable>>, width: Int): Int =
        measurables[BAND].sumOf { it.minIntrinsicHeight(width) } + measurables[NOTE].sumOf { it.minIntrinsicHeight(width) } + row

    private companion object {
        const val BAND = 0
        const val NOTE = 4
        const val COUNT = 10

        /** What the model or the draft keeps beside the count. */
        val LEAST_BESIDE = 80.dp
    }
}

/** The first [width] pixels of a layer. */
private class StartOf(private val width: Int) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val seen = width.toFloat().coerceAtMost(size.width)
        return Outline.Rectangle(if (layoutDirection == LayoutDirection.Ltr) Rect(0f, 0f, seen, size.height) else Rect(size.width - seen, 0f, size.width, size.height))
    }
}
