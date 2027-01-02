package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutModifier
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.platform.LocalHapticFeedback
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
import dev.usetroupe.android.core.design.CardTitle
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.answer
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.softEnd
import dev.usetroupe.android.core.design.visible
import kotlin.math.ceil
import kotlin.math.roundToInt

/** The most a card over the input shows of the part that scrolls. */
internal val CardBodyMax = 264.dp

/** A height every layout can be given: an endless one would overflow the sums below. */
internal const val MAX_ROOM = 1 shl 15

/**
 * What the agent waits on, over the composer and on its surface: [title], [note], [body], which is the only
 * part that scrolls, [more] when the body does not fit or is [cut], then [buttons].
 *
 * [brief] says the body in one row. It takes the place of note, body and more while the card is [folded],
 * and when there is no room for two lines of the body. With still less room [least] stands alone over the
 * buttons: the title and the brief in one row. A card without these two has what it asks at the top of its
 * [body], and lets its title go. [body] has the full width and sets its own sides; the other parts start at
 * the text edge.
 */
@Composable
internal fun DecisionCard(
    tag: String,
    buttons: @Composable () -> Unit,
    bodyMax: Dp = CardBodyMax,
    folded: Boolean = false,
    cut: Boolean = false,
    title: @Composable () -> Unit = {},
    note: @Composable () -> Unit = {},
    more: @Composable () -> Unit = {},
    brief: @Composable () -> Unit = {},
    least: @Composable () -> Unit = {},
    body: @Composable () -> Unit,
) {
    val motion = TroupeTheme.motion
    val fold = animateFloatAsState(if (folded) 1f else 0f, motion.card(taller = !folded), label = "decision-fold")
    val shown = remember { Animatable(if (motion.reduced) 1f else 0f) }
    LaunchedEffect(Unit) { shown.animateTo(1f, motion.part(appearing = true)) }
    val clock = LocalButtonsClock.current
    CompositionLocalProvider(LocalTextEdge provides TroupeLayout.RaisedInset, LocalRowEnd provides TroupeLayout.RaisedEnd) {
        Layout(
            contents = listOf(title, note, body, more, brief, least, buttons),
            modifier = Modifier
                .fillMaxWidth()
                .testTag(tag)
                .hairlineBottom(TroupeTheme.colors.border)
                .semantics { liveRegion = LiveRegionMode.Polite }
                .graphicsLayer { alpha = shown.value },
            measurePolicy = remember(bodyMax, cut, clock, fold) { DecisionCardPolicy(bodyMax, cut, clock) { fold.value } },
        )
    }
}

/** The sides of the words in a [DecisionCard], for its body. */
internal val DecisionSides = PaddingValues(start = TroupeLayout.RaisedInset, end = TroupeLayout.RaisedEnd)

private class DecisionCardPolicy(
    private val bodyMax: Dp,
    private val cut: Boolean,
    private val clock: ButtonsClock?,
    private val fold: () -> Float,
) : MultiContentMeasurePolicy {
    private val Density.top get() = 14.dp.roundToPx()
    private val Density.bottom get() = 12.dp.roundToPx()
    private val Density.titleGap get() = 9.dp.roundToPx()
    private val Density.buttonGap get() = 12.dp.roundToPx()

    /** Over a brief row. Under one, and under "Show all", there is no gap: a row tall enough to tap has air of its own. */
    private val Density.briefTop get() = 2.dp.roundToPx()
    private val Density.leastBody get() = lineOf(TextStyle(fontSize = 16.sp, lineHeight = 22.sp))
    private val Density.start get() = TroupeLayout.RaisedInset.roundToPx()
    private val Density.end get() = TroupeLayout.RaisedEnd.roundToPx()

    /** The body [text] high, with "Show all" under it when that is not all of it. */
    private class Open(val note: Placeable?, val text: Int, val more: Placeable?, val height: Int)

    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val wide = constraints.maxWidth
        val (titles, notes, bodies, mores, briefs) = measurables
        fun Measurable.inText() = measure(Constraints(maxWidth = (wide - start - end).coerceAtLeast(0), maxHeight = MAX_ROOM))
        val room = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        if (room == 0) clock?.stop()
        val brief = briefs.firstOrNull()?.inText()
        val alone = measurables[5].firstOrNull()?.inText()
        val under = (wide - 2 * end).coerceAtLeast(0)
        val asks = titles.firstOrNull()?.inText()
        val over = if (asks == null) top else top + asks.height + if (brief == null) titleGap else 0
        val least = over + if (brief == null) leastBody + buttonGap else briefTop + brief.height
        val answers = measurables.last().single().let {
            it.measure(Constraints(maxWidth = under, maxHeight = maxOf(room - bottom - least, it.minIntrinsicHeight(under))))
        }
        val free = room - bottom - answers.height
        val title = asks?.takeIf { least <= free }
        val head = if (title == null) 0 else top + title.height

        val body = bodies.single()
        val all = body.maxIntrinsicHeight(wide)
        val more = mores.firstOrNull()?.inText()
        fun open(note: Placeable?): Open {
            val above = (note?.height ?: 0) + if (title == null) top else titleGap
            val left = free - head - above
            val most = minOf(bodyMax.roundToPx(), left - buttonGap)
            if (more == null || all <= most && !cut) {
                val text = minOf(all, most).coerceAtLeast(0)
                return Open(note, text, null, above + text + buttonGap)
            }
            val text = minOf(all, bodyMax.roundToPx(), left - more.height).coerceAtLeast(0)
            return Open(note, text, more, above + text + more.height)
        }
        val enough = minOf(all, 2 * leastBody)
        val note = if (title == null) null else notes.firstOrNull()?.inText()
        val open = note?.let { open(it) }?.takeIf { it.text >= enough } ?: open(null)
        val folded = when {
            brief == null -> 0f
            title == null || open.text < enough -> 1f
            else -> fold()
        }

        val row = if (title == null) alone else brief
        val short = if (row == null) 0 else briefTop + row.height
        val middle = (open.height + (short - open.height) * folded).roundToInt().coerceIn(0, (free - head).coerceAtLeast(0))
        // Measured also when it is folded: the layout may never settle over a part that is asked for its height and then left alone.
        val text = body.measure(Constraints(maxWidth = wide, maxHeight = (open.text + middle - open.height).coerceAtLeast(0)))
        return layout(wide, head + middle + answers.height + bottom) {
            clock?.start()
            title?.placeRelative(start, top)
            if (folded < 1f) {
                val seen: GraphicsLayerScope.() -> Unit = { alpha = 1f - folded }
                open.note?.placeRelativeWithLayer(start, head, layerBlock = seen)
                val y = head + if (title == null) top else titleGap + (open.note?.height ?: 0)
                text.placeRelativeWithLayer(0, y, layerBlock = seen)
                // At the end of a fold less is left than this row and what is over it. It gives way upwards, never onto the buttons.
                open.more?.let { it.placeRelativeWithLayer(start, minOf(y + text.height, head + middle - it.height), layerBlock = seen) }
            }
            if (folded > 0f) row?.placeRelativeWithLayer(start, head + minOf(briefTop, middle - row.height)) { alpha = folded }
            answers.placeRelative(end, head + middle)
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<List<IntrinsicMeasurable>>, width: Int): Int {
        val answers = measurables.last().single().minIntrinsicHeight((width - 2 * end).coerceAtLeast(0))
        val alone = measurables[5].firstOrNull()?.minIntrinsicHeight((width - start - end).coerceAtLeast(0))
        return answers + bottom + if (alone == null) top + leastBody + buttonGap else briefTop + alone
    }
}

/**
 * Since when the buttons of a card are there to tap. A card without room is composed, measured with no height
 * and not placed, so what counts is its place: from the first time, and again from when it comes back.
 */
internal class ButtonsClock {
    private var placed = false
    var since = 0L
        private set

    fun start() {
        if (!placed) since = SystemClock.uptimeMillis()
        placed = true
    }

    fun stop() {
        placed = false
    }
}

/** The clock of the request over the composer. A sheet has none: it is there as soon as it is composed. */
internal val LocalButtonsClock = staticCompositionLocalOf<ButtonsClock?> { null }

/**
 * Lets an answer through once what it answers has been there for a moment, so a tap meant for what was under
 * the finger before never answers it. The phone ticks on an answer.
 */
@Stable
internal class AnswerGate(private val guardMs: Long, private val haptics: HapticFeedback, private val clock: ButtonsClock?) {
    private var since = SystemClock.uptimeMillis()

    /** What it answers has only now come into view. */
    fun restart() {
        since = SystemClock.uptimeMillis()
    }

    fun open(action: () -> Unit) {
        if (permissionTapAllowed(maxOf(since, clock?.since ?: 0L), SystemClock.uptimeMillis(), guardMs)) action()
    }

    fun answer(action: () -> Unit) = open {
        haptics.answer()
        action()
    }
}

/** The [AnswerGate] of [request], in a [DecisionCard] from the moment its buttons are on the screen. */
@Composable
internal fun rememberAnswerGate(
    request: Any,
    guardMs: Long = PERMISSION_ACTIVATION_GUARD_MS,
    clock: ButtonsClock? = LocalButtonsClock.current,
): AnswerGate {
    val haptics = LocalHapticFeedback.current
    return remember(request, clock) { AnswerGate(guardMs, haptics, clock) }
}

/** The title of a [DecisionCard]: the question, with the amber dot of a chat that needs you. */
@Composable
internal fun DecisionTitle(text: String, modifier: Modifier = Modifier) =
    CardTitle(visible(text), modifier, mark = RowMark.Dot(TroupeTheme.colors.warning, "Needs you"))

/** The muted words under a title: who asks and where. */
@Composable
internal fun DecisionNote(text: String, modifier: Modifier = Modifier) {
    Text(visible(text), style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground, modifier = modifier.padding(top = 1.dp))
}

/** A button of a [DecisionCard]. The one [primary] is blue, unless the words typed under the card are what goes out. */
@Composable
internal fun DecisionButton(label: String, modifier: Modifier = Modifier, primary: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    TroupeButton(
        text = visible(label),
        onClick = onClick,
        modifier = modifier,
        variant = if (primary) TroupeButtonVariant.Primary else TroupeButtonVariant.Secondary,
        size = TroupeButtonSize.Phone,
        enabled = enabled,
    )
}

/** The part of a card that scrolls, with a soft lower edge while there is more below. */
@Composable
internal fun Modifier.cardScroll(state: ScrollState = rememberScrollState()): Modifier = softEnd(state).verticalScroll(state)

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
