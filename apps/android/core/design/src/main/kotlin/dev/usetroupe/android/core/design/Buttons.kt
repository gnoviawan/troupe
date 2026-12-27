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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.material3.LocalTextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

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
enum class TroupeButtonSize(val height: Dp, val horizontalPadding: Dp) {
    Default(40.dp, 16.dp),
    Sm(36.dp, 12.dp),
    Lg(44.dp, 32.dp),
    Touch(44.dp, 16.dp),

    /** A square 44dp icon button with button chrome (the composer's send / stop). */
    Icon(44.dp, 0.dp),
}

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
    val shape = TroupeRadii.LgShape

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
            .padding(horizontal = size.horizontalPadding),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(
            LocalContentColor provides contentColor,
            LocalTextStyle provides TroupeTheme.typography.button,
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
            Icon(leadingIcon, contentDescription = null, modifier = Modifier.size(16.dp), tint = LocalContentColor.current)
        }
        Text(text = text, style = LocalTextStyle.current, color = LocalContentColor.current, maxLines = 1)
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
 */
fun Modifier.keycap(shape: Shape = TroupeRadii.MdShape): Modifier = composed {
    troupeShadow(TroupeTheme.shadows.keycap, shape, fill = TroupeTheme.colors.keycapFill)
}
