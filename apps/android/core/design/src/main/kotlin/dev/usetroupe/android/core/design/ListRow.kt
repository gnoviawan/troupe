package dev.usetroupe.android.core.design

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.AlignmentLine
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * What hangs in the gutter left of a row's words. [label] is what a screen reader says for it: leave it
 * out only when the row says the same in words.
 */
@Immutable
sealed interface RowMark {
    val label: String?

    /** 8dp: `warning` needs you, `info` or `primary` unread, `success` runs. */
    data class Dot(val color: Color, override val label: String? = null) : RowMark

    /** 12dp, muted: it works. */
    data class Spinner(override val label: String? = null) : RowMark

    /** 14dp for a failure, 12dp for a pin. */
    data class Glyph(
        val icon: ImageVector,
        val tint: Color = Color.Unspecified,
        val size: Dp = 14.dp,
        override val label: String? = null,
    ) : RowMark
}

/** Weight does the work of a list: unread stands out, old steps back. */
enum class RowWeight(internal val font: FontWeight) {
    Unread(FontWeight.SemiBold),
    Live(FontWeight.Medium),
    Old(FontWeight.Normal),
}

/**
 * A row of a page's list: a mark in the gutter, a title with a time or count at its end, and a second
 * line with a strong part (the project) and a quiet part that fades (what happens). At least 58dp, or
 * 44dp without a second line. A press fills it after 50ms.
 *
 * @param title an `AnnotatedString` marks what a search found
 * @param meta a time, a count or a stat, tabular; an `AnnotatedString` colours its parts
 * @param quietColor `warning` when it needs you, `destructive` when it failed; muted otherwise
 * @param glyph 13dp in front of the second line, or of the title in a row without one, for an agent's mark
 * @param leading takes the 48dp in front of the words and moves them over, for a [TickBox]
 * @param trailing follows [meta] on the first line
 * @param onLongClick ticks the phone by itself. [onLongClickLabel] says what it does ("Open the chat menu")
 */
@Composable
fun ListRow(
    title: CharSequence,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    mark: RowMark? = null,
    weight: RowWeight = RowWeight.Live,
    meta: CharSequence? = null,
    strong: String? = null,
    quiet: CharSequence? = null,
    quietColor: Color = Color.Unspecified,
    glyph: (@Composable () -> Unit)? = null,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
    onLongClickLabel: String? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val edge = LocalTextEdge.current
    val second = strong != null || quiet != null
    Box(
        modifier
            .fillMaxWidth()
            .combinedClickable(
                interactionSource = null,
                indication = null,
                role = Role.Button,
                onLongClick = onLongClick,
                onLongClickLabel = onLongClickLabel,
                onClick = onClick,
            )
            .pressFill()
            .heightIn(min = if (second) TroupeLayout.RowTwoLines else TroupeLayout.RowOneLine),
        contentAlignment = Alignment.CenterStart,
    ) {
        val vertical = if (second) 9.dp else 11.dp
        if (mark != null) {
            MarkSlot(mark, edge, type.listTitle, Modifier.align(Alignment.TopStart).padding(top = vertical))
        }
        if (leading != null) {
            Box(Modifier.padding(start = edge - LEADING_OVERHANG).size(TroupeTouch.Target), contentAlignment = Alignment.Center) { leading() }
        }
        Column(
            Modifier
                .fillMaxWidth()
                .padding(
                    start = if (leading == null) edge else edge - LEADING_OVERHANG + TroupeTouch.Target,
                    end = LocalRowEnd.current,
                    top = vertical,
                    bottom = vertical,
                ),
            verticalArrangement = Arrangement.spacedBy(1.dp),
        ) {
            FirstLine(
                title = title,
                style = type.listTitle.copy(fontWeight = weight.font),
                glyph = glyph.takeIf { !second },
                end = {
                    if (meta != null) {
                        Text(meta.annotated(), style = type.meta, color = colors.mutedForeground, maxLines = 1, modifier = Modifier.alignByBaseline())
                    }
                    trailing?.invoke(this)
                },
            )
            if (second) SecondLine(strong, quiet, quietColor, glyph)
        }
    }
}

private val LEADING_OVERHANG = 14.dp
private val QUIET_FADE = 20.dp
private val GLYPH = 13.dp
private val GLYPH_GAP = 7.dp

/**
 * The title with [end] beside it. At a large text size [end] goes under a title whose longest word would
 * break in the middle: a file is known by its whole name. In a [tightLine] it also goes under a title that is
 * cut or fades beside it and is whole on a line of its own. One that is cut either way keeps [end] beside it.
 */
@Composable
private fun FirstLine(title: CharSequence, style: TextStyle, glyph: (@Composable () -> Unit)?, end: @Composable RowScope.() -> Unit) {
    if (glyph != null) {
        Row(horizontalArrangement = Arrangement.spacedBy(GLYPH_GAP)) {
            Box(Modifier.size(width = GLYPH, height = sizeOf("0", style).height), contentAlignment = Alignment.Center) { glyph() }
            Box(Modifier.weight(1f)) { FirstLine(title, style, glyph = null, end) }
        }
        return
    }
    val large = largeText()
    val longestWord = if (large) title.split(' ').maxOf { sizeOf(it, style).width } else 0.dp
    val measurer = if (tightLine()) rememberTextMeasurer() else null
    Layout(
        content = {
            NameLine(title, style, TroupeTheme.colors.foreground)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), content = end)
        },
    ) { (words, side), constraints ->
        val width = constraints.maxWidth
        val sidePart = side.measure(Constraints(maxWidth = width))
        val room = if (sidePart.width == 0) width else (width - sidePart.width - 12.dp.roundToPx()).coerceAtLeast(0)
        val fade = if (large) 0 else FadeWidth.roundToPx()
        fun TextMeasurer.cutsAt(width: Int) = measure(
            title.annotated(),
            style,
            softWrap = large,
            maxLines = if (large) 2 else 1,
            constraints = Constraints(maxWidth = (width - fade).coerceAtLeast(0)),
        ).hasVisualOverflow
        val under = longestWord.roundToPx() > room || measurer != null && sidePart.width > 0 && measurer.cutsAt(room) && !measurer.cutsAt(width)
        val wordsPart = words.measure(Constraints.fixedWidth(if (under) width else room))
        val wordsLine = wordsPart[FirstBaseline]
        val sideLine = sidePart[FirstBaseline]
        val drop = if (wordsLine == AlignmentLine.Unspecified || sideLine == AlignmentLine.Unspecified) 0 else wordsLine - sideLine
        val wordsTop = if (under) 0 else (-drop).coerceAtLeast(0)
        val sideTop = if (under) wordsPart.height else drop.coerceAtLeast(0)
        layout(width, maxOf(wordsTop + wordsPart.height, sideTop + sidePart.height)) {
            wordsPart.placeRelative(0, wordsTop)
            sidePart.placeRelative(if (under) 0 else width - sidePart.width, sideTop)
        }
    }
}

/** In a [tightLine] nothing of [strong] is cut: it wraps, and [quiet] makes room for it. */
@Composable
private fun SecondLine(strong: String?, quiet: CharSequence?, quietColor: Color, glyph: (@Composable () -> Unit)?) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.listSecond
    val large = largeText()
    val tight = tightLine()
    // Beside the first line, also when there is a second one.
    val glyphHeight = if (tight) sizeOf("0", style).height else GLYPH
    Row(horizontalArrangement = Arrangement.spacedBy(GLYPH_GAP), verticalAlignment = if (tight) Alignment.Top else Alignment.CenterVertically) {
        if (glyph != null) Box(Modifier.size(width = GLYPH, height = glyphHeight), contentAlignment = Alignment.Center) { glyph() }
        val name: @Composable (Modifier) -> Unit = { modifier ->
            Text(
                strong.orEmpty(),
                style = style,
                color = colors.secondaryForeground,
                maxLines = if (tight) 2 else 1,
                overflow = TextOverflow.Ellipsis,
                modifier = modifier,
            )
        }
        val words: @Composable (Modifier) -> Unit = { modifier ->
            Text(
                (quiet ?: "").annotated(),
                style = style,
                color = if (quietColor.isSpecified) quietColor else colors.mutedForeground,
                maxLines = if (large) 2 else 1,
                softWrap = large,
                overflow = if (large) TextOverflow.Ellipsis else TextOverflow.Clip,
                modifier = modifier.then(if (large) Modifier else Modifier.fadeEnd(QUIET_FADE)),
            )
        }
        when {
            strong == null -> if (quiet != null) words(Modifier.weight(1f))
            quiet == null -> name(Modifier)
            tight -> BesideOrUnder(Modifier.weight(1f), fade = if (large) 0.dp else QUIET_FADE, name = { name(Modifier) }, words = { words(Modifier) })
            else -> {
                name(Modifier.widthAtMost(0.45f))
                words(Modifier.weight(1f))
            }
        }
    }
}

/** [words] stand beside [name] while it takes less than half or both fit in one line in front of the [fade], else under it. */
@Composable
private fun BesideOrUnder(modifier: Modifier, fade: Dp, name: @Composable () -> Unit, words: @Composable () -> Unit) {
    Layout(
        content = {
            name()
            words()
        },
        modifier = modifier,
    ) { (first, second), constraints ->
        val width = constraints.maxWidth
        val gap = 7.dp.roundToPx()
        val wants = first.maxIntrinsicWidth(Constraints.Infinity)
        val beside = wants <= width * 0.45f || wants + gap + second.maxIntrinsicWidth(Constraints.Infinity) + fade.roundToPx() <= width
        val nameLine = first.measure(Constraints(maxWidth = width))
        val start = if (beside) nameLine.width + gap else 0
        val wordsLine = second.measure(Constraints.fixedWidth((width - start).coerceAtLeast(0)))
        val top = if (beside) 0 else nameLine.height
        layout(width, maxOf(nameLine.height, top + wordsLine.height)) {
            nameLine.placeRelative(0, 0)
            wordsLine.placeRelative(start, top)
        }
    }
}

/** Centres the mark in the gutter on the first line: 15dp from the side on a page, 11dp in a card. */
@Composable
internal fun MarkSlot(mark: RowMark, edge: Dp, firstLine: TextStyle, modifier: Modifier) {
    val line = sizeOf("0", firstLine).height
    Box(modifier.size(width = edge * (30f / 28f), height = line), contentAlignment = Alignment.Center) {
        val named = mark.label?.let { words -> Modifier.semantics { contentDescription = words } } ?: Modifier
        when (mark) {
            is RowMark.Dot -> Box(named.size(8.dp).background(mark.color, TroupeRadii.Full))
            is RowMark.Spinner -> TroupeSpinner(named, size = 12.dp)
            is RowMark.Glyph -> Icon(
                mark.icon,
                contentDescription = null,
                tint = if (mark.tint.isSpecified) mark.tint else TroupeTheme.colors.mutedForeground,
                modifier = named.size(mark.size),
            )
        }
    }
}

/**
 * The label over a group of rows, a heading for a screen reader. [count] sits at the end, muted. With
 * [onEndClick] the end is a button instead ("All"), darker and heavier than a count. In a sheet use `top = 14.dp`.
 */
@Composable
fun SectionLabel(
    text: String,
    modifier: Modifier = Modifier,
    count: Int? = null,
    end: String? = count?.toString(),
    onEndClick: (() -> Unit)? = null,
    top: Dp = 18.dp,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = LocalTextEdge.current, end = LocalRowEnd.current, top = top, bottom = 3.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, style = type.sectionLabel, color = colors.mutedForeground, modifier = Modifier.weight(1f).semantics { heading() })
        when {
            end == null -> Unit
            onEndClick == null -> {
                // A count that changes fades where it stands.
                val motion = TroupeTheme.motion
                AnimatedContent(end, transitionSpec = { motion.partIn togetherWith motion.partOut }, label = "section-end") {
                    Text(it, style = type.meta, color = colors.mutedForeground)
                }
            }
            else -> Text(
                end,
                Modifier.clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onEndClick),
                style = type.sectionLabel,
                color = colors.secondaryForeground,
            )
        }
    }
}
