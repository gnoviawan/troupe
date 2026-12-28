package dev.usetroupe.android.feature.chat.work

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ShimmerText
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/*
 * Shared pieces of the work rows: the chat row metrics, the chevron, the "chat" collapse, the
 * comet spinner, the thinking label and the diff stat.
 */

/** `CHAT_ROW_MIN_H` / `CHAT_HIT_MIN_H` on a coarse pointer (`chat-layout.ts:44,59`). */
internal val ChatRowMinHeight: Dp = 44.dp

/** A chevron turns in 150ms on the strong ease-out, both ways (`docs/design/motion.md`). */
@Composable
internal fun chevronAngle(open: Boolean, openAngle: Float = 90f): Float {
    val reduced = TroupeTheme.reducedMotion
    val angle by animateFloatAsState(
        targetValue = if (open) openAngle else 0f,
        animationSpec = if (reduced) snap() else tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "chevron",
    )
    return angle
}

/** A 13dp (or [size]) chevron that turns 90deg when [open]. */
@Composable
internal fun DisclosureChevron(
    open: Boolean,
    modifier: Modifier = Modifier,
    size: Dp = 13.dp,
    tint: Color = androidx.compose.material3.LocalContentColor.current,
    icon: androidx.compose.ui.graphics.vector.ImageVector = TroupeIcons.ChevronRight,
    openAngle: Float = 90f,
) {
    Icon(
        imageVector = icon,
        contentDescription = null,
        tint = tint,
        modifier = modifier.size(size).rotate(chevronAngle(open, openAngle)),
    )
}

/** Remembered collapse state, so a caller can tell when a close has finished. */
@Composable
internal fun rememberCollapseState(open: Boolean): MutableTransitionState<Boolean> {
    val state = remember { MutableTransitionState(open) }
    state.targetState = open
    return state
}

/** True once a close has run to the end. */
internal val MutableTransitionState<Boolean>.isFolded: Boolean get() = isIdle && !currentState

/**
 * `CollapseExpandMotion motion="chat"`: the height grows 0 -> auto over 250ms on the smooth-out
 * curve, no opacity, clipped; instant under reduced motion (`collapse-expand-motion.tsx:28-31`).
 */
@Composable
internal fun ColumnScope.ChatCollapse(
    state: MutableTransitionState<Boolean>,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val reduced = TroupeTheme.reducedMotion
    AnimatedVisibility(
        visibleState = state,
        modifier = modifier,
        enter = if (reduced) EnterTransition.None else expandVertically(tween(TroupeDurations.FAST, easing = TroupeEasing.SmoothOut), expandFrom = Alignment.Top),
        exit = if (reduced) ExitTransition.None else shrinkVertically(tween(TroupeDurations.FAST, easing = TroupeEasing.SmoothOut), shrinkTowards = Alignment.Top),
    ) {
        content()
    }
}

@Composable
internal fun ColumnScope.ChatCollapse(open: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    ChatCollapse(rememberCollapseState(open), modifier, content)
}

/**
 * The "comet" spinner: a ring 12% of its size thick whose stroke fades from transparent to the ink
 * round to a head dot at the top, one lap per 500ms; still under reduced motion
 * (`ui/spinner.tsx`, `index.css:1510-1559`).
 */
@Composable
internal fun CometSpinner(
    modifier: Modifier = Modifier,
    size: Dp = 13.dp,
    color: Color = TroupeTheme.colors.mutedForeground,
) {
    val reduced = TroupeTheme.reducedMotion
    val turn = if (reduced) {
        null
    } else {
        rememberInfiniteTransition(label = "comet").animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(tween(TroupeDurations.VERY_SLOW, easing = LinearEasing)),
            label = "comet-turn",
        )
    }
    Canvas(modifier.size(size)) {
        val stroke = this.size.minDimension * 0.12f
        val radius = (this.size.minDimension - stroke) / 2f
        rotate(turn?.value ?: 0f) {
            drawCircle(
                brush = Brush.sweepGradient(
                    0f to color.copy(alpha = 0f),
                    0.25f to color.copy(alpha = 0f),
                    1f to color,
                    center = center,
                ),
                radius = radius,
                style = Stroke(width = stroke, cap = StrokeCap.Round),
            )
            // Sweep gradients start at 3 o'clock; the head sits where the tail ends.
            drawCircle(color = color, radius = stroke * 0.75f, center = Offset(center.x + radius, center.y))
        }
    }
}

/**
 * `ThinkingStatus`: a status line that shimmers while its state holds and swaps to the next line
 * (out: up 8dp and fade over 150ms; in: from 8dp below after a 50ms gap). Settled lines take
 * [settledColor] (`ThinkingStatus.tsx`, `index.css:1563-1650`).
 */
@Composable
internal fun ThinkingLabel(
    text: String,
    shimmer: Boolean,
    modifier: Modifier = Modifier,
    style: TextStyle = TroupeTheme.typography.row,
    settledColor: Color = TroupeTheme.colors.mutedForeground,
) {
    val reduced = TroupeTheme.reducedMotion
    AnimatedContent(
        targetState = text,
        modifier = modifier,
        transitionSpec = {
            if (reduced) {
                EnterTransition.None togetherWith ExitTransition.None
            } else {
                val swap = TroupeDurations.QUICK
                val ease = TroupeEasing.InOut
                (
                    fadeIn(tween(swap, delayMillis = 50, easing = ease)) +
                        slideInVertically(tween(swap, delayMillis = 50, easing = ease)) { it / 3 }
                    ) togetherWith (
                    fadeOut(tween(swap, easing = ease)) + slideOutVertically(tween(swap, easing = ease)) { -it / 3 }
                    )
            }
        },
        label = "thinking-swap",
    ) { line ->
        if (shimmer) {
            ShimmerText(text = line, style = style)
        } else {
            Text(text = line, style = style, color = settledColor, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** `DiffStat`: `+N` green, then ` −N` red only when lines came out; nothing when both are 0. */
@Composable
internal fun diffStatText(added: Int, removed: Int, alwaysShowAdded: Boolean = false): AnnotatedString? {
    if (!alwaysShowAdded && added <= 0 && removed <= 0) return null
    val colors = TroupeTheme.colors
    return buildAnnotatedString {
        withStyle(SpanStyle(color = colors.success)) { append("+$added") }
        if (removed > 0) withStyle(SpanStyle(color = colors.destructive)) { append(" −$removed") }
    }
}

@Composable
internal fun DiffStat(added: Int, removed: Int, modifier: Modifier = Modifier, alwaysShowAdded: Boolean = false) {
    val text = diffStatText(added, removed, alwaysShowAdded) ?: return
    Text(text = text, style = TroupeTheme.typography.numeric, maxLines = 1, softWrap = false, modifier = modifier)
}

/** A 1dp rule down the start edge (`border-l`), drawn so the content keeps its padding. */
internal fun Modifier.startRule(color: Color, width: Dp = 1.dp): Modifier = drawBehind {
    val w = width.toPx()
    drawLine(color, Offset(w / 2f, 0f), Offset(w / 2f, size.height), strokeWidth = w)
}

/** A thought's light markdown: `**bold**` in the foreground at 600, `` `code` `` in mono on muted. */
@Composable
internal fun thoughtAnnotated(text: String): AnnotatedString {
    val colors = TroupeTheme.colors
    val mono = TroupeTheme.typography.code
    return remember(text, colors) {
        buildAnnotatedString {
            var i = 0
            while (i < text.length) {
                when {
                    text.startsWith("**", i) && text.indexOf("**", i + 2) > i + 2 -> {
                        val end = text.indexOf("**", i + 2)
                        withStyle(SpanStyle(fontWeight = FontWeight.SemiBold, color = colors.foreground)) {
                            append(text, i + 2, end)
                        }
                        i = end + 2
                    }
                    text[i] == '`' && text.indexOf('`', i + 1) > i + 1 -> {
                        val end = text.indexOf('`', i + 1)
                        withStyle(SpanStyle(fontFamily = mono.fontFamily, background = colors.muted.copy(alpha = 0.45f))) {
                            append(text, i + 1, end)
                        }
                        i = end + 1
                    }
                    else -> {
                        append(text[i])
                        i++
                    }
                }
            }
        }
    }
}

/** Transparent until pressed, then `foreground` at [alpha] (rows on the popover). */
@Composable
internal fun pressFill(interaction: MutableInteractionSource, alpha: Float = 0.06f): Color {
    val pressed by interaction.collectIsPressedAsState()
    return if (pressed) TroupeTheme.colors.foreground.copy(alpha = alpha) else Color.Transparent
}
