package dev.usetroupe.android.core.design

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min

/** Where a popover's trigger sits, in root coordinates. Set with [popoverAnchor]. */
@Stable
class PopoverAnchor {
    var bounds by mutableStateOf<Rect?>(null)
        internal set
}

/** Records this element as [anchor]'s trigger. */
fun Modifier.popoverAnchor(anchor: PopoverAnchor): Modifier =
    onGloballyPositioned { anchor.bounds = it.boundsInRoot() }

/** `ui/popover.tsx`: `rounded-md`. */
private val PopoverShape = RoundedCornerShape(TroupeRadii.Md)

/** `ui/popover.tsx`: `sideOffset = 4`. */
private val SideOffset = 4.dp

/** `ui/popover.tsx`: `collisionPadding = 8`, and `max-w-[calc(100vw-1rem)]`. */
private val CollisionPadding = 8.dp

/**
 * A Radix popover (`ui/popover.tsx`, `side="bottom" align="start"`) drawn in the caller's layout:
 * call it as the last child of a full-size [BoxScope] that also holds the trigger. The card opens
 * 4dp under [anchor], aligned to its start and pushed back inside an 8dp margin; it is `popover`
 * with a 1dp `border`, `rounded-md`, `shadow-md` and 8dp padding (`HostSwitcher`'s `w-80 p-2`).
 *
 * A tap outside closes it without reaching what lies beneath, and system back closes it before
 * the screen under it. It stays in the same window as its host, so the shell's screenshots and
 * semantics see it. Opens and closes with [rememberMenuMotion].
 */
@Composable
fun BoxScope.TroupePopover(
    visible: Boolean,
    anchor: PopoverAnchor,
    onDismissRequest: () -> Unit,
    width: Dp = 320.dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    BackHandler(enabled = visible, onBack = onDismissRequest)
    val trigger = anchor.bounds
    val motion = rememberMenuMotion(visible && trigger != null)
    if (!motion.rendered || trigger == null) return
    val colors = TroupeTheme.colors
    val density = LocalDensity.current
    var origin by remember { mutableStateOf(Rect.Zero) }
    BoxWithConstraints(
        Modifier
            .matchParentSize()
            .onGloballyPositioned { origin = it.boundsInRoot() }
            .then(with(motion) { Modifier.menuFade() })
            .pointerInput(onDismissRequest) { detectTapGestures { onDismissRequest() } },
    ) {
        val cardWidth = min(width, maxWidth - CollisionPadding * 2)
        val offset = with(density) {
            val margin = CollisionPadding.toPx()
            val maxX = (maxWidth - CollisionPadding - cardWidth).toPx()
            val x = (trigger.left - origin.left).coerceIn(margin, maxX.coerceAtLeast(margin))
            val y = trigger.bottom - origin.top + SideOffset.toPx()
            IntOffset(x.toInt(), y.toInt())
        }
        Column(
            Modifier
                .offset { offset }
                .width(cardWidth)
                .then(with(motion) { Modifier.menuScale(TransformOrigin(0f, 0f)) })
                .troupeShadow(TroupeTheme.shadows.md, PopoverShape, fill = colors.popover)
                .border(TroupeHairline.Regular, colors.border, PopoverShape)
                // Taps inside the card stay in the card.
                .pointerInput(Unit) { detectTapGestures { } }
                // CSS lays the 1px border out; a Compose border only paints, so pad past it.
                .padding(TroupeHairline.Regular)
                .padding(8.dp),
            content = content,
        )
    }
}
