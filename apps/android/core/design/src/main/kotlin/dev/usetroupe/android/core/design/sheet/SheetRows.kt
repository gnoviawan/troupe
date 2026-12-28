package dev.usetroupe.android.core.design.sheet

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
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
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.NameLine
import dev.usetroupe.android.core.design.SwitchTrack
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.annotated
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.largeText
import dev.usetroupe.android.core.design.mirrorInRtl
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.core.design.sizeOf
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
            content = { CompositionLocalProvider(LocalInSheetGroup provides true, content = content) },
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

/** True inside a [SheetGroup] card, which gives its rows the card's sizes. */
private val LocalInSheetGroup = compositionLocalOf { false }

/** The sizes of a row: in a [SheetGroup] card, or straight on a sheet or a settings page. */
private class RowSizes(
    val oneLine: Dp,
    val twoLines: Dp,
    val start: Dp,
    val end: Dp,
    val chevronEnd: Dp,
    val vertical: Dp,
    val gap: Dp,
    val icon: Dp,
    val chevron: Dp,
    val title: TextStyle,
    val second: TextStyle,
    val value: TextStyle,
)

@Composable
private fun rowSizes(inGroup: Boolean): RowSizes {
    val type = TroupeTheme.typography
    if (inGroup) {
        return RowSizes(48.dp, 60.dp, 14.dp, 10.dp, 10.dp, 8.dp, 12.dp, 18.dp, 14.dp, type.sheetRowTitle, type.sheetRowSubtitle, type.sheetRowTitle)
    }
    return RowSizes(
        oneLine = TroupeLayout.SheetRow,
        twoLines = TroupeLayout.SheetRow,
        start = LocalTextEdge.current,
        end = LocalRowEnd.current,
        // The chevron's own margin puts its point on the row's end.
        chevronEnd = LocalRowEnd.current - 4.dp,
        vertical = 6.dp,
        gap = 14.dp,
        icon = 20.dp,
        chevron = 18.dp,
        title = type.listTitle.copy(fontWeight = FontWeight.Normal),
        second = type.listSecond,
        value = type.listSecond,
    )
}

/**
 * A row of a sheet or a settings page: icon, words, value, then a chevron or a control. At least 52dp,
 * from the text edge of the surface ([LocalTextEdge]). A press fills it with 7% `foreground` after 50ms.
 * In a [SheetGroup] card it has the card's sizes: 48dp, or 60dp with a subtitle, and a 10% press.
 * The [selected] row fills with `foreground` at 10%, never a tick.
 *
 * @param selected leave it out on a row that opens or does something: a screen reader says "Not selected"
 *   for `false`, which belongs in a list where one is picked
 * @param subtitle the second line; an `AnnotatedString` colours its parts ("3 need you, 2 working")
 * @param overline a muted line above the title (the model sheet's "Provider")
 * @param leading an avatar, a logo or a `RowTile` in place of [icon]
 * @param value 14sp muted at the end; under the words when the text is large
 * @param danger the row deletes: words and icon in `destructive`
 * @param warning the pick is a risk: words and icon in `warning`, and [subtitle] says why
 * @param reason why the row is not [enabled], in place of [subtitle]. A row that is off says why
 * @param end a control of its own after the value: a `TroupeSwitch`, a small button
 * @param onLongClickLabel what a long press does, for a screen reader ("Project actions")
 */
@Composable
fun SheetRow(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: CharSequence? = null,
    overline: String? = null,
    icon: ImageVector? = null,
    leading: (@Composable () -> Unit)? = null,
    value: CharSequence? = null,
    chevron: Boolean = false,
    selected: Boolean? = null,
    enabled: Boolean = true,
    danger: Boolean = false,
    warning: Boolean = false,
    reason: String? = null,
    end: (@Composable () -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
    onLongClickLabel: String? = null,
    onClick: (() -> Unit)? = null,
) {
    val inGroup = LocalInSheetGroup.current
    val interaction = remember { MutableInteractionSource() }
    val touch = if (onClick == null) {
        // The branch that is on has nothing to tap, and still says that it is the one.
        if (selected == true) Modifier.semantics(mergeDescendants = true) { this.selected = true } else Modifier
    } else {
        Modifier
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onLongClick = onLongClick,
                onLongClickLabel = onLongClickLabel,
                onClick = onClick,
            )
            .then(if (selected == null) Modifier else Modifier.semantics { this.selected = selected })
            .then(if (inGroup) Modifier else Modifier.pressFill(enabled))
    }
    val pressed by interaction.collectIsPressedAsState()
    RowBody(
        title = title,
        modifier = modifier,
        touch = touch,
        filled = selected == true || (inGroup && pressed && enabled),
        subtitle = if (enabled || reason == null) subtitle else reason,
        overline = overline,
        icon = icon,
        leading = leading,
        value = value,
        chevron = chevron,
        enabled = enabled,
        danger = danger,
        warning = warning,
        end = end,
    )
}

/**
 * A [SheetRow] that is one switch: a tap anywhere on it turns it over, and a screen reader reads the
 * words with On or Off. [reason] says why it does not move ("This phone can only watch").
 *
 * @param dimmed what it switches does nothing here; [subtitle] says why, and the switch still moves
 * @param action a small button that repairs what is wrong ("Sign in"): before the switch, or under the words when the text is large
 */
@Composable
fun SheetSwitchRow(
    title: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    subtitle: CharSequence? = null,
    icon: ImageVector? = null,
    leading: (@Composable () -> Unit)? = null,
    enabled: Boolean = true,
    reason: String? = null,
    dimmed: Boolean = false,
    action: (@Composable () -> Unit)? = null,
) {
    val interaction = remember { MutableInteractionSource() }
    RowBody(
        title = title,
        modifier = modifier,
        touch = Modifier
            .toggleable(
                value = checked,
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = onCheckedChange,
            )
            .pressFill(enabled),
        subtitle = if (enabled || reason == null) subtitle else reason,
        icon = icon,
        leading = leading,
        enabled = enabled && !dimmed,
        action = action,
        end = { SwitchTrack(checked, enabled, interaction) },
    )
}

@Composable
private fun RowBody(
    title: String,
    modifier: Modifier,
    touch: Modifier,
    filled: Boolean = false,
    subtitle: CharSequence? = null,
    overline: String? = null,
    icon: ImageVector? = null,
    leading: (@Composable () -> Unit)? = null,
    value: CharSequence? = null,
    chevron: Boolean = false,
    enabled: Boolean = true,
    danger: Boolean = false,
    warning: Boolean = false,
    action: (@Composable () -> Unit)? = null,
    end: (@Composable () -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val inGroup = LocalInSheetGroup.current
    val sizes = rowSizes(inGroup)
    val fill by animateColorAsState(
        colors.foreground.copy(alpha = if (filled) 0.10f else 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "row-fill",
    )
    val ink = when {
        !enabled -> colors.disabledForeground
        danger -> colors.destructive
        warning -> colors.warning
        else -> colors.foreground
    }
    val iconTint = when {
        inGroup -> colors.mutedForeground
        !enabled || danger || warning -> ink
        else -> colors.secondaryForeground
    }
    val hasLeading = leading != null || icon != null
    val under = !inGroup && largeText()
    BoxWithConstraints(
        modifier
            .layoutId(if (hasLeading) DividerAfterIcon else DividerPlain)
            .fillMaxWidth()
            .background(fill)
            .then(touch),
        contentAlignment = Alignment.CenterStart,
    ) {
        val valueMax = maxWidth * 0.45f
        val valueUnder = value != null && !inGroup && (under || !fitsBeside(title, value, valueMax, maxWidth, hasLeading, chevron, sizes))
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = if (subtitle != null || overline != null) sizes.twoLines else sizes.oneLine)
                .padding(start = sizes.start, end = if (chevron) sizes.chevronEnd else sizes.end, top = sizes.vertical, bottom = sizes.vertical),
            horizontalArrangement = Arrangement.spacedBy(sizes.gap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            when {
                leading != null -> Box(if (inGroup) Modifier.size(sizes.icon) else Modifier, contentAlignment = Alignment.Center) { leading() }
                icon != null -> Icon(icon, contentDescription = null, tint = iconTint, modifier = Modifier.size(sizes.icon))
            }
            Column(Modifier.weight(1f)) {
                if (overline != null) FadingLine(overline, sizes.second, colors.mutedForeground)
                if (inGroup) FadingLine(title, sizes.title, ink) else NameLine(title, sizes.title, ink)
                if (subtitle != null) {
                    if (inGroup) {
                        FadingLine(subtitle, sizes.second, colors.mutedForeground)
                    } else {
                        Text(subtitle.annotated(), style = sizes.second, color = colors.mutedForeground)
                    }
                }
                if (valueUnder && value != null) Text(value.annotated(), style = sizes.value, color = colors.mutedForeground)
                if (under && action != null) Box(Modifier.padding(top = 8.dp)) { action() }
            }
            if (value != null && !valueUnder) {
                Text(
                    text = value.annotated(),
                    style = sizes.value,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = valueMax),
                )
            }
            if (!under) action?.invoke()
            end?.invoke()
            if (chevron) {
                Icon(
                    TroupeIcons.ChevronRight,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.size(sizes.chevron).mirrorInRtl(),
                )
            }
        }
    }
}

/** A row is known by its title, so on a narrow phone the value makes room for it. */
@Composable
private fun fitsBeside(title: String, value: CharSequence, valueMax: Dp, width: Dp, leading: Boolean, chevron: Boolean, sizes: RowSizes): Boolean {
    val ends = sizes.start + if (chevron) sizes.chevronEnd + sizes.chevron + sizes.gap else sizes.end
    val words = width - ends - if (leading) sizes.icon + sizes.gap else 0.dp
    return sizeOf(title, sizes.title).width + sizes.gap + minOf(sizeOf(value.toString(), sizes.value).width, valueMax) <= words
}

@Composable
private fun FadingLine(text: CharSequence, style: TextStyle, color: Color) {
    Text(
        text = text.annotated(),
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
            .background(colors.muted, TroupeRadii.XlShape)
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
