package dev.usetroupe.android.core.design.sheet

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.troupeShadow

/** Where a row's top hairline starts: at the text, 14dp, or 44dp past an 18dp icon. */
private data class SheetDividerInset(val inset: Dp)

private val DividerPlain = SheetDividerInset(14.dp)
private val DividerAfterIcon = SheetDividerInset(44.dp)

/** Divider rows found at the last layout, read back while drawing. */
private class DividerLines {
    var ys = FloatArray(0)
    var insets = FloatArray(0)
}

/**
 * A titled group of sheet rows (`SheetGroup`, `ui/mobile-sheet.tsx:390-414`): a 28dp label row
 * aligned to the bottom (15/18 `muted-foreground`), then a card (`muted`, `shadow-control`, 12dp
 * radius) whose rows are split by 0.5dp `--popover-edge` hairlines inset to the text column.
 */
@Composable
fun SheetGroup(
    modifier: Modifier = Modifier,
    label: String? = null,
    content: @Composable () -> Unit,
) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    val lines = remember { DividerLines() }
    Column(modifier.fillMaxWidth()) {
        if (label != null) {
            Box(
                Modifier.fillMaxWidth().height(28.dp).padding(start = 4.dp, end = 4.dp, bottom = 4.dp),
                contentAlignment = Alignment.BottomStart,
            ) {
                Text(
                    text = label,
                    style = TroupeTheme.typography.sheetRowSubtitle,
                    color = colors.mutedForeground,
                    modifier = Modifier.semantics { heading() },
                )
            }
        }
        Layout(
            content = content,
            modifier = Modifier
                .fillMaxWidth()
                .troupeShadow(shadows.control, TroupeRadii.XlShape, fill = colors.muted)
                .clip(TroupeRadii.XlShape)
                .drawWithContent {
                    drawContent()
                    val stroke = TroupeHairline.Thin.toPx()
                    for (i in lines.ys.indices) {
                        val y = lines.ys[i] + stroke / 2f
                        drawLine(colors.popoverEdge, Offset(lines.insets[i], y), Offset(size.width, y), stroke)
                    }
                },
        ) { measurables, constraints ->
            val rowConstraints = constraints.copy(minHeight = 0)
            val placeables = measurables.map { it.measure(rowConstraints) }
            val ys = FloatArray((placeables.size - 1).coerceAtLeast(0))
            val insets = FloatArray(ys.size)
            var y = 0
            placeables.forEachIndexed { i, placeable ->
                if (i > 0) {
                    ys[i - 1] = y.toFloat()
                    val inset = (measurables[i].layoutId as? SheetDividerInset ?: DividerPlain).inset
                    insets[i - 1] = inset.toPx()
                }
                y += placeable.height
            }
            lines.ys = ys
            lines.insets = insets
            val width = constraints.maxWidth
            layout(width, y.coerceIn(constraints.minHeight, constraints.maxHeight)) {
                var top = 0
                placeables.forEach {
                    it.placeRelative(0, top)
                    top += it.height
                }
            }
        }
    }
}

/**
 * A sheet row (`SheetRow`, `ui/mobile-sheet.tsx:446-533`): 48dp, or 60dp with a subtitle; padding
 * 8 / 14 / 10, gap 12. Title 15/20 and subtitle 15/18 fade out at the end. The trailing [value]
 * (15/20 muted) takes at most 45% of the row, then a 14dp chevron. Pressed and [selected] rows fill
 * with `foreground` at 10%, never a tick.
 *
 * @param leading an 18dp slot (an avatar, a project icon); [icon] fills it with a muted glyph
 * @param overline a muted line above the title (the model sheet's "Provider")
 */
@Composable
fun SheetRow(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    overline: String? = null,
    icon: ImageVector? = null,
    leading: (@Composable () -> Unit)? = null,
    value: String? = null,
    chevron: Boolean = false,
    selected: Boolean = false,
    enabled: Boolean = true,
    onClick: (() -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        if (selected || (pressed && enabled)) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "row-fill",
    )
    val isSelected = selected
    val hasLeading = leading != null || icon != null
    val tall = subtitle != null || overline != null
    BoxWithConstraints(
        modifier
            .layoutId(if (hasLeading) DividerAfterIcon else DividerPlain)
            .fillMaxWidth()
            .background(fill)
            .then(
                if (onClick != null) {
                    Modifier
                        .clickable(
                            interactionSource = interaction,
                            indication = null,
                            enabled = enabled,
                            role = Role.Button,
                            onClick = onClick,
                        )
                        .semantics { this.selected = isSelected }
                } else {
                    Modifier
                },
            ),
    ) {
        val valueMax = maxWidth * 0.45f
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = if (tall) 60.dp else 48.dp)
                .padding(start = 14.dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            when {
                leading != null -> Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) { leading() }
                icon != null -> Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
            }
            Column(Modifier.weight(1f)) {
                if (overline != null) {
                    FadingLine(overline, type.sheetRowSubtitle, colors.mutedForeground)
                }
                FadingLine(title, type.sheetRowTitle, if (enabled) colors.foreground else colors.disabledForeground)
                if (subtitle != null) {
                    FadingLine(subtitle, type.sheetRowSubtitle, colors.mutedForeground)
                }
            }
            if (value != null) {
                Text(
                    text = value,
                    style = type.sheetRowTitle,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = valueMax),
                )
            }
            if (chevron) {
                Icon(
                    TroupeIcons.ChevronRight,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.size(14.dp),
                )
            }
        }
    }
}

@Composable
private fun FadingLine(text: String, style: androidx.compose.ui.text.TextStyle, color: Color) {
    Text(
        text = text,
        style = style,
        color = color,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Clip,
        modifier = Modifier.fillMaxWidth().fadeEnd(),
    )
}

/**
 * A sheet's search field (`SheetSearchField`, `ui/mobile-sheet.tsx:582-615`): a 44dp well in the
 * `background` fill, 12dp radius, padding 14, a 16dp search glyph and 16dp text. It never takes
 * focus on its own, so the keyboard does not cover the list.
 */
@Composable
fun SheetSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    label: String,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    Row(
        modifier
            .fillMaxWidth()
            .height(44.dp)
            .background(colors.background, TroupeRadii.XlShape)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Search,
            ),
            modifier = Modifier.weight(1f).semantics { contentDescription = label },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (value.isEmpty()) {
                        Text(placeholder, style = style, color = colors.mutedForeground, maxLines = 1)
                    }
                    inner()
                }
            },
        )
    }
}
