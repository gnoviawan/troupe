package dev.usetroupe.android.core.design

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutModifier
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.ParentDataModifier
import androidx.compose.ui.semantics.Role
import androidx.compose.material3.LocalTextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset

/** `ui/button.tsx` variants that phones use. */
enum class TroupeButtonVariant {
    /** Filled `primary-fill` with the emboss (`default` / `composer`). One per view. */
    Primary,

    /** Raised `control-fill` with `shadow-control` (`secondary` / `outline`). */
    Secondary,

    /** No fill until pressed, then `secondary`. */
    Ghost,

    /** Filled `destructive-fill`. */
    Destructive,
}

/** `ui/button.tsx` sizes. [Touch] is the phone floor: 44dp tall, a 48dp hit area. */
enum class TroupeButtonSize(
    val height: Dp,
    val horizontalPadding: Dp,
    internal val shape: Shape = TroupeRadii.LgShape,
    internal val iconSize: Dp = 16.dp,
    internal val labelLines: Int = 1,
) {
    Default(40.dp, 16.dp),
    Sm(36.dp, 12.dp),
    Lg(44.dp, 32.dp),
    Touch(44.dp, 16.dp),

    /** A square 44dp icon button with button chrome (the composer's send / stop). */
    Icon(44.dp, 0.dp),

    /**
     * The button of a phone page, card or sheet: 44dp tall, 13dp corners. Two or more go in a [ButtonRow].
     * A long label takes more lines, up to five, and only then ends in an ellipsis.
     */
    Phone(44.dp, 14.dp, TroupeRadii.ButtonShape, 18.dp, PHONE_LABEL_LINES),

    /** [Phone] beside a line of text: 36dp tall, 11dp corners, 14sp. */
    PhoneSmall(36.dp, 12.dp, TroupeRadii.ButtonSmallShape, 16.dp, PHONE_LABEL_LINES),
}

private const val PHONE_LABEL_LINES = 5

/**
 * A Troupe button: 8dp radius, 15/24 medium label, 16dp icons with an 8dp gap. Primary, secondary
 * and destructive buttons squeeze to 0.97 while pressed; ghost buttons change fill only.
 */
@Composable
fun TroupeButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    variant: TroupeButtonVariant = TroupeButtonVariant.Primary,
    size: TroupeButtonSize = TroupeButtonSize.Touch,
    enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val shape = size.shape

    val fillTarget: Color
    val contentColor: Color
    var shadow = TroupeShadow.None
    var disabledAlpha = 0.5f
    when (variant) {
        TroupeButtonVariant.Primary -> {
            fillTarget = when {
                !enabled -> colors.muted
                pressed -> colors.primaryFillActive
                else -> colors.primaryFill
            }
            contentColor = if (enabled) colors.primaryForeground else colors.disabledForeground
            if (enabled) shadow = shadows.emboss
            disabledAlpha = 1f
        }
        TroupeButtonVariant.Secondary -> {
            fillTarget = colors.controlFill
            contentColor = colors.foreground
            shadow = shadows.control
            disabledAlpha = 0.6f
        }
        TroupeButtonVariant.Ghost -> {
            fillTarget = if (pressed && enabled) colors.secondary else Color.Transparent
            contentColor = if (pressed) colors.ghostHoverForeground else colors.foreground
        }
        TroupeButtonVariant.Destructive -> {
            fillTarget = if (pressed) colors.destructiveFill.copy(alpha = 0.9f) else colors.destructiveFill
            contentColor = colors.destructiveForeground
        }
    }
    val fill by animateColorAsState(fillTarget, tween(TroupeDurations.PRESS, easing = TroupeEasing.Out), label = "button-fill")
    val scales = variant != TroupeButtonVariant.Ghost

    Row(
        modifier = modifier
            .then(if (size == TroupeButtonSize.Phone && variant == TroupeButtonVariant.Primary) MainWidth else Modifier)
            .then(if (scales) Modifier.pressScale(interaction, enabled) else Modifier)
            .alpha(if (enabled) 1f else disabledAlpha)
            .troupeShadow(shadow, shape, fill = fill)
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            )
            // A minimum, so a label at a large font size, or on two lines, is not cut.
            .heightIn(min = size.height)
            .then(if (size == TroupeButtonSize.Icon) Modifier.size(size.height) else Modifier)
            .then(if (size == TroupeButtonSize.Phone) PhoneSides else Modifier.padding(horizontal = size.horizontalPadding)),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(
            LocalContentColor provides contentColor,
            LocalTextStyle provides if (size == TroupeButtonSize.PhoneSmall) TroupeTheme.typography.control else TroupeTheme.typography.button,
        ) {
            content()
        }
    }
}

/** A text button, with an optional 16dp leading icon. */
@Composable
fun TroupeButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    variant: TroupeButtonVariant = TroupeButtonVariant.Primary,
    size: TroupeButtonSize = TroupeButtonSize.Touch,
    enabled: Boolean = true,
    leadingIcon: ImageVector? = null,
) {
    TroupeButton(onClick = onClick, modifier = modifier, variant = variant, size = size, enabled = enabled) {
        if (leadingIcon != null) {
            Icon(leadingIcon, contentDescription = null, modifier = Modifier.size(size.iconSize), tint = LocalContentColor.current)
        }
        val wraps = size.labelLines > 1
        Text(
            text = text,
            style = LocalTextStyle.current,
            color = LocalContentColor.current,
            textAlign = if (wraps) TextAlign.Center else null,
            overflow = if (wraps) TextOverflow.Ellipsis else TextOverflow.Clip,
            maxLines = size.labelLines,
            modifier = if (wraps) Modifier.padding(vertical = 8.dp) else Modifier,
        )
    }
}

/**
 * A 44dp round icon button (sheet headers, the app header): no scale, pressed fill
 * `foreground` at 10% (`ui/mobile-sheet.tsx:31-32`).
 */
@Composable
fun TroupeIconButton(
    icon: ImageVector,
    contentDescription: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    size: Dp = TroupeTouch.Floor,
    iconSize: Dp = 18.dp,
    tint: Color = TroupeTheme.colors.foreground,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        if (pressed) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "icon-button-fill",
    )
    Box(
        modifier = modifier
            .size(size)
            .background(fill, TroupeRadii.Full)
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            tint = if (enabled) tint else colors.disabledForeground,
            modifier = Modifier.size(iconSize),
        )
    }
}

/**
 * `.keycap`: the neutral "you are here" selection, `--keycap-fill` with `--keycap-shadow`
 * (`index.css:1218-1225`). Never a coloured bar or a tick. The radius stays at the call site.
 *
 * On a `muted` track or in a sheet, [raised] lifts it by 5% `foreground` in the dark theme, where the
 * keycap has the colour of the track.
 */
fun Modifier.keycap(shape: Shape = TroupeRadii.MdShape, raised: Boolean = false): Modifier = composed {
    val colors = TroupeTheme.colors
    val fill = if (raised && colors.isDark) colors.foreground.copy(alpha = 0.05f).compositeOver(colors.keycapFill) else colors.keycapFill
    troupeShadow(TroupeTheme.shadows.keycap, shape, fill = fill)
}

/**
 * How far the buttons of a card reach out past its words, to the start. [RaisedCard] sets it, so they
 * begin 14dp from the card's side, as far as they end from the other one.
 */
internal val LocalButtonOutset = compositionLocalOf { 0.dp }

/** The sides of a [TroupeButtonSize.Phone] button: 14dp, down to 8dp so that a line of large words stays one line. */
private object PhoneSides : LayoutModifier {
    val Tight = 8.dp

    override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
        val wide = TroupeButtonSize.Phone.horizontalPadding.roundToPx()
        val spare = if (constraints.hasBoundedWidth) (constraints.maxWidth - measurable.maxIntrinsicWidth(Constraints.Infinity)) / 2 else wide
        val side = spare.coerceIn(Tight.roundToPx(), wide)
        val label = measurable.measure(constraints.offset(horizontal = -2 * side))
        return layout(label.width + 2 * side, label.height) { label.placeRelative(side, 0) }
    }
}

/** A button of a [ButtonRow] that is no wider than its words; the others share the room. */
fun Modifier.ownWidth(): Modifier = this then OwnWidth

private object OwnWidth : ParentDataModifier {
    override fun Density.modifyParentData(parentData: Any?): Any = OwnWidth
}

/** The [TroupeButtonVariant.Primary] button, which a [ButtonRow] makes the widest. An [ownWidth] from outside goes before it. */
private object MainWidth : ParentDataModifier {
    override fun Density.modifyParentData(parentData: Any?): Any = MainWidth
}

/** What the main button of a line takes, and what each other one does: 1.3 to 1. */
private const val MAIN_PARTS = 13
private const val OTHER_PARTS = 10

/**
 * The buttons of a card, 8dp apart. They share the width, but for one with [ownWidth]: the main button gets
 * 1.3 parts and each other one 1, as long as every label fits, with smaller sides if need be; else the longer
 * label has the wider one. When they do not fit on a line their sides get smaller first. Then one that does
 * not fit beside the others goes to the next line, and a label longer than a whole line wraps in its button,
 * so no option loses its words. Use [TroupeButtonSize.Phone] in it. In a [RaisedCard] it starts at the right
 * place by itself.
 *
 * @param equal the buttons of a line are equally wide, as long as every label fits, with smaller sides if need be; else the longer label has the wider one
 */
@Composable
fun ButtonRow(modifier: Modifier = Modifier, equal: Boolean = false, content: @Composable () -> Unit) {
    val outset = LocalButtonOutset.current
    Layout(content, modifier.fillMaxWidth()) { measurables, constraints ->
        val gap = 8.dp.roundToPx()
        val out = outset.roundToPx()
        val width = constraints.maxWidth + out
        val tighter = 2 * (TroupeButtonSize.Phone.horizontalPadding - PhoneSides.Tight).roundToPx()
        val oneLine = measurables.sumOf { it.maxIntrinsicWidth(Constraints.Infinity) - tighter + gap } - gap <= width
        val lines = mutableListOf<MutableList<Pair<Measurable, Int>>>()
        var used = 0
        measurables.forEach { button ->
            val natural = button.maxIntrinsicWidth(Constraints.Infinity).coerceAtMost(width)
            if (lines.isEmpty() || !oneLine && used + gap + natural > width) {
                lines += mutableListOf(button to natural)
                used = natural
            } else {
                lines.last() += button to natural
                used += gap + natural
            }
        }
        val placed = lines.map { line ->
            val shared = width - gap * (line.size - 1)
            if (line.none { it.first.parentData === OwnWidth }) {
                val parts = line.map { if (!equal && it.first.parentData === MainWidth) MAIN_PARTS else OTHER_PARTS }
                val widths = parts.map { shared * it / parts.sum() }
                val chosen = equal || MAIN_PARTS in parts
                if (chosen && line.indices.all { line[it].second - tighter <= widths[it] }) {
                    return@map line.mapIndexed { i, (button, _) -> button.measure(Constraints.fixedWidth(widths[i])) }
                }
            }
            val over = shared - line.sumOf { it.second }
            val growing = line.filter { over < 0 || it.first.parentData !== OwnWidth }.ifEmpty { line }
            val spare = Math.floorDiv(over, growing.size)
            line.map { it.first.measure(Constraints.fixedWidth(it.second + if (it in growing) spare else 0)) }
        }
        val heights = placed.map { line -> line.maxOf { it.height } }
        layout(constraints.maxWidth, heights.sum() + gap * (heights.size - 1).coerceAtLeast(0)) {
            var y = 0
            placed.forEachIndexed { i, line ->
                var x = -out
                line.forEach {
                    it.placeRelative(x, y)
                    x += it.width + gap
                }
                y += heights[i] + gap
            }
        }
    }
}
