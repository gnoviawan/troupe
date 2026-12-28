package dev.usetroupe.android.core.design

import android.content.Context
import android.provider.Settings
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.StartOffset
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The app's curves (`index.css:263-278`). */
object TroupeEasing {
    /** `--ease-out`: presses, collapse, dialogs. */
    val Out: Easing = CubicBezierEasing(0.23f, 1f, 0.32f, 1f)

    /** `--ease-smooth-out`: menus, popovers, accordion. */
    val SmoothOut: Easing = CubicBezierEasing(0.22f, 1f, 0.36f, 1f)

    /** `--ease-drawer`: sheets, drawers, a pushed screen and a pushed sheet view. */
    val Drawer: Easing = CubicBezierEasing(0.32f, 0.72f, 0f, 1f)

    /** `--ease-in-out`: on-screen moves, typing dots. */
    val InOut: Easing = CubicBezierEasing(0.77f, 0f, 0.175f, 1f)

    /** `--ease-bounce`: the one bounce (the "new changes" dot pop). */
    val Bounce: Easing = CubicBezierEasing(0.34f, 1.36f, 0.64f, 1f)
}

/** Durations in ms (`index.css:269-275` and the patterns in `docs/design/motion.md`). */
object TroupeDurations {
    const val STAGGER = 40
    const val MICRO = 80
    const val QUICK = 150
    const val FAST = 250
    const val MEDIUM = 350
    const val SLOW = 400
    const val VERY_SLOW = 500

    /** Bottom sheets, and the push and pop of a view inside one (`index.css:832-840`). */
    const val SHEET_OPEN = 300
    const val SHEET_CLOSE = 200

    /** A screen pushed over another, and the way back. */
    const val PAGE_IN = 250
    const val PAGE_OUT = 200

    /** A card that gets taller, or shorter. */
    const val CARD_OPEN = 250
    const val CARD_CLOSE = 200

    /** A part that comes in where it stands, and one that leaves. */
    const val PART_IN = 150
    const val PART_OUT = 90

    /** A switch's thumb, and the keycap of a segment. */
    const val SWITCH = 200
    const val SEGMENT = 250

    /** A row waits this long before it fills, so a scroll does not light it up. */
    const val ROW_FILL_AFTER = 50
    const val ROW_FILL_IN = 60

    const val DIALOG_IN = 200
    const val DIALOG_OUT = 140
    const val PRESS = 150
    const val SHIMMER = 2000
    const val TYPING_DOTS = 1000
    const val CARET = 1000
    const val SPINNER = 900
}

/**
 * True when the system's "Remove animations" is on (`ANIMATOR_DURATION_SCALE == 0`). Every Troupe
 * animation then takes its instant path.
 */
val LocalReducedMotion = staticCompositionLocalOf { false }

internal fun Context.animationsRemoved(): Boolean =
    Settings.Global.getFloat(contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

private val NotSliding = mutableStateOf(false)

/**
 * True while the screen this is read on slides in or out. Work that can wait for the screen to land
 * (a long transcript's first rows) waits for it, so the slide keeps its frames.
 */
val LocalScreenSliding = staticCompositionLocalOf<State<Boolean>> { NotSliding }

/** A tween on [easing], or an instant snap under reduced motion. */
fun <T> troupeTween(durationMs: Int, easing: Easing, reduced: Boolean): AnimationSpec<T> =
    if (reduced) snap() else tween(durationMs, easing = easing)

/**
 * The press of a main button: scale 0.97 on the strong ease-out over 150ms (`ui/button.tsx:13`).
 * Only primary, secondary and destructive buttons use it; rows, chips and icon buttons change fill.
 */
fun Modifier.pressScale(interactionSource: InteractionSource, enabled: Boolean = true): Modifier = composed {
    val pressed by interactionSource.collectIsPressedAsState()
    val reduced = LocalReducedMotion.current
    val scale by animateFloatAsState(
        targetValue = if (pressed && enabled && !reduced) 0.97f else 1f,
        animationSpec = tween(TroupeDurations.PRESS, easing = TroupeEasing.Out),
        label = "press",
    )
    graphicsLayer {
        scaleX = scale
        scaleY = scale
    }
}

/**
 * Thinking shimmer: a highlight band sweeps left to right across muted text, 2000ms linear
 * (`.t-shimmer`, `index.css:1463-1500`). Reduced motion shows the muted text still.
 */
@Composable
fun ShimmerText(
    text: String,
    modifier: Modifier = Modifier,
    style: TextStyle = TroupeTheme.typography.row,
    base: Color = TroupeTheme.colors.mutedForeground,
    highlight: Color = TroupeTheme.colors.foreground,
) {
    val reduced = LocalReducedMotion.current
    val sweep = if (reduced) {
        null
    } else {
        val transition = rememberInfiniteTransition(label = "shimmer")
        transition.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(tween(TroupeDurations.SHIMMER, easing = LinearEasing)),
            label = "shimmer-sweep",
        )
    }
    Text(
        text = text,
        style = style,
        color = base,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier
            .graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
            .drawWithContent {
                drawContent()
                val t = sweep?.value ?: return@drawWithContent
                // The CSS band is 0.8 of the width and travels from -1x to 2x of it.
                val w = size.width
                val center = -w + 3f * w * t
                drawRect(
                    brush = Brush.horizontalGradient(
                        0f to Color.Transparent,
                        0.5f to highlight,
                        1f to Color.Transparent,
                        startX = center - 0.4f * w,
                        endX = center + 0.4f * w,
                    ),
                    blendMode = BlendMode.SrcAtop,
                )
            },
    )
}

/**
 * The spinner: a ring 12% of its size thick that fades from nothing round to a solid head (`ui/spinner.tsx`),
 * one lap per 900ms. Still under reduced motion.
 */
@Composable
fun TroupeSpinner(
    modifier: Modifier = Modifier,
    size: Dp = 16.dp,
    tint: Color = TroupeTheme.colors.mutedForeground,
) {
    val reduced = LocalReducedMotion.current
    val angle = if (reduced) {
        null
    } else {
        rememberInfiniteTransition(label = "spinner").animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(tween(TroupeDurations.SPINNER, easing = LinearEasing)),
            label = "spinner-angle",
        )
    }
    Spacer(
        modifier
            .size(size)
            .graphicsLayer { rotationZ = angle?.value ?: 0f }
            .drawWithCache {
                val ring = this.size.minDimension
                val stroke = ring * 0.12f
                // The head is a dot a little wider than the ring; it stays inside the box.
                val head = stroke * 0.75f
                val radius = ring / 2f - head
                val center = this.size.center
                val tail = Brush.sweepGradient(
                    0f to tint.copy(alpha = 0f),
                    0.25f to tint.copy(alpha = 0f),
                    1f to tint,
                    center = center,
                )
                onDrawBehind {
                    drawCircle(tail, radius, center, style = Stroke(stroke))
                    // A sweep starts at 3 o'clock: there the tail ends.
                    drawCircle(tint, head, Offset(center.x + radius, center.y))
                }
            },
    )
}

/**
 * "Agent is typing": three dots hop 3dp and grow 0.8 -> 1 on a 1s `--ease-in-out` loop, staggered
 * (`typing-bounce`, `index.css:130-141`). Reduced motion shows three still dots.
 */
@Composable
fun TypingDots(
    modifier: Modifier = Modifier,
    color: Color = TroupeTheme.colors.mutedForeground,
    dotSize: Dp = 4.dp,
) {
    val reduced = LocalReducedMotion.current
    val transition = rememberInfiniteTransition(label = "typing")
    Row(modifier = modifier, horizontalArrangement = Arrangement.spacedBy(dotSize)) {
        repeat(3) { index ->
            val phase = if (reduced) {
                null
            } else {
                transition.animateFloat(
                    initialValue = 0f,
                    targetValue = 0f,
                    animationSpec = infiniteRepeatable(
                        animation = keyframes {
                            durationMillis = TroupeDurations.TYPING_DOTS
                            0f at 0 using TroupeEasing.InOut
                            1f at 400 using TroupeEasing.InOut
                            0f at 800
                            0f at 1000
                        },
                        repeatMode = RepeatMode.Restart,
                        initialStartOffset = StartOffset(index * 160),
                    ),
                    label = "dot-$index",
                )
            }
            Box(
                Modifier
                    .size(dotSize)
                    .graphicsLayer {
                        val p = phase?.value ?: 1f
                        translationY = -3.dp.toPx() * p
                        val s = 0.8f + 0.2f * p
                        scaleX = s
                        scaleY = s
                        alpha = 0.5f + 0.5f * p
                    }
                    .background(color, TroupeRadii.Full),
            )
        }
    }
}

/** The streaming caret: 2dp wide, 1.1em tall, a 1s step-end blink (`ChatMessage.tsx:598`). */
@Composable
fun StreamingCaret(
    modifier: Modifier = Modifier,
    height: Dp = 16.5.dp,
    color: Color = TroupeTheme.colors.foreground,
) {
    val reduced = LocalReducedMotion.current
    val t = if (reduced) {
        null
    } else {
        rememberInfiniteTransition(label = "caret").animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(tween(TroupeDurations.CARET, easing = LinearEasing)),
            label = "caret-phase",
        )
    }
    Box(
        modifier
            .width(2.dp)
            .height(height)
            .graphicsLayer { alpha = if ((t?.value ?: 0f) < 0.5f) 1f else 0f }
            .background(color),
    )
}
