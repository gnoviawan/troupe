package dev.usetroupe.android.core.design.sheet

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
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
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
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
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.WordsField
import dev.usetroupe.android.core.design.annotated
import dev.usetroupe.android.core.design.largeText
import dev.usetroupe.android.core.design.mirrorInRtl
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.core.design.sizeOf

/**
 * A row of a sheet or a settings page: icon, words, value, then a chevron or a control. At least 52dp,
 * from the text edge of the surface ([LocalTextEdge]). A press fills it with 7% `foreground` after 50ms.
 * The [selected] row fills with `foreground` at 10%, never a tick.
 *
 * @param selected leave it out on a row that opens or does something: a screen reader says "Not selected"
 *   for `false`, which belongs in a list where one is picked
 * @param subtitle the second line; an `AnnotatedString` colours its parts ("3 need you, 2 working")
 * @param subtitleLines the most lines [subtitle] takes, for words that come from outside: a page behind the row has them in full
 * @param leading an avatar, a logo or a `RowTile` in place of [icon]
 * @param value 14sp muted at the end; under the words when the text is large
 * @param danger the row deletes: words and icon in `destructive`
 * @param warning the pick is a risk: words and icon in `warning`, and [subtitle] says why
 * @param reason why the row is not [enabled], in place of [subtitle]. A row that is off says why
 * @param end a control of its own after the value: a `TroupeSwitch`, a small button
 * @param action a small button that is what the row is for: before [end], or under the words when the text is large or the phone narrow
 * @param turnsInto what else the row can say while it is on the screen: it has the room for that from the start, so nothing moves
 * @param onLongClickLabel what a long press does, for a screen reader ("Project actions")
 */
@Composable
fun SheetRow(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: CharSequence? = null,
    subtitleLines: Int = Int.MAX_VALUE,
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
    action: (@Composable () -> Unit)? = null,
    turnsInto: List<RowWords> = emptyList(),
    onLongClick: (() -> Unit)? = null,
    onLongClickLabel: String? = null,
    onClick: (() -> Unit)? = null,
) {
    val touch = if (onClick == null) {
        // The branch that is on has nothing to tap, and still says that it is the one.
        if (selected == true) Modifier.semantics(mergeDescendants = true) { this.selected = true } else Modifier
    } else {
        Modifier
            .combinedClickable(
                interactionSource = null,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onLongClick = onLongClick,
                onLongClickLabel = onLongClickLabel,
                onClick = onClick,
            )
            .then(if (selected == null) Modifier else Modifier.semantics { this.selected = selected })
            .pressFill(enabled)
    }
    RowBody(
        title = title,
        modifier = modifier,
        touch = touch,
        filled = selected == true,
        subtitle = if (enabled || reason == null) subtitle else reason,
        subtitleLines = if (enabled || reason == null) subtitleLines else Int.MAX_VALUE,
        icon = icon,
        leading = leading,
        value = value,
        chevron = chevron,
        enabled = enabled,
        danger = danger,
        warning = warning,
        action = action,
        turnsInto = turnsInto,
        end = end,
    )
}

/** The title and the subtitle of a [SheetRow]. */
@Immutable
data class RowWords(val title: String, val subtitle: String)

/**
 * A [SheetRow] that is one switch: a tap anywhere on it turns it over, and a screen reader reads the
 * words with On or Off. [reason] says why it does not move ("This phone can only watch").
 *
 * @param dimmed what it switches does nothing here; [subtitle] says why, and the switch still moves
 * @param action a small button that repairs what is wrong ("Sign in"): before the switch, or under the words when the text is large or the phone narrow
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
    subtitleLines: Int = Int.MAX_VALUE,
    icon: ImageVector? = null,
    leading: (@Composable () -> Unit)? = null,
    value: CharSequence? = null,
    chevron: Boolean = false,
    enabled: Boolean = true,
    danger: Boolean = false,
    warning: Boolean = false,
    action: (@Composable () -> Unit)? = null,
    turnsInto: List<RowWords> = emptyList(),
    end: (@Composable () -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val second = type.listSecond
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
        !enabled || danger || warning -> ink
        else -> colors.secondaryForeground
    }
    val nameStyle = type.listTitle.copy(fontWeight = FontWeight.Normal)
    val under = largeText()
    BoxWithConstraints(
        modifier
            .fillMaxWidth()
            .background(fill)
            .then(touch),
        contentAlignment = Alignment.CenterStart,
    ) {
        val actionUnder = under || maxWidth < NARROW
        val valueMax = maxWidth * 0.45f
        val valueUnder = value != null && (under || !fitsBeside(title, nameStyle, value, second, valueMax, maxWidth, leading != null || icon != null, chevron))
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = TroupeLayout.SheetRow)
                // The chevron's own margin puts its point on the row's end.
                .padding(start = LocalTextEdge.current, end = LocalRowEnd.current - if (chevron) 4.dp else 0.dp, top = 6.dp, bottom = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            when {
                leading != null -> leading()
                icon != null -> Icon(icon, contentDescription = null, tint = iconTint, modifier = Modifier.size(20.dp))
            }
            Column(Modifier.weight(1f)) {
                Box {
                    turnsInto.forEach { NameLine(it.title, nameStyle, Color.Transparent, Modifier.clearAndSetSemantics {}) }
                    NameLine(title, nameStyle, ink)
                }
                Box {
                    turnsInto.forEach { Text(it.subtitle, Modifier.clearAndSetSemantics {}, style = second, color = Color.Transparent, maxLines = subtitleLines) }
                    if (subtitle != null) Text(subtitle.annotated(), style = second, color = colors.mutedForeground, maxLines = subtitleLines, overflow = TextOverflow.Ellipsis)
                }
                if (valueUnder && value != null) Text(value.annotated(), style = second, color = colors.mutedForeground)
                if (actionUnder && action != null) Box(Modifier.padding(top = 8.dp)) { action() }
            }
            if (value != null && !valueUnder) {
                Text(
                    text = value.annotated(),
                    style = second,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = valueMax),
                )
            }
            if (!actionUnder) action?.invoke()
            end?.invoke()
            if (chevron) {
                Icon(
                    TroupeIcons.ChevronRight,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.size(18.dp).mirrorInRtl(),
                )
            }
        }
    }
}

/** Less than this, and a button beside the words breaks them in the middle. */
private val NARROW = 360.dp

/** A row is known by its title, so on a narrow phone the value makes room for it. */
@Composable
private fun fitsBeside(title: String, titleStyle: TextStyle, value: CharSequence, valueStyle: TextStyle, valueMax: Dp, width: Dp, leading: Boolean, chevron: Boolean): Boolean {
    val ends = LocalTextEdge.current + LocalRowEnd.current + if (chevron) 28.dp else 0.dp
    val words = width - ends - if (leading) 34.dp else 0.dp
    return sizeOf(title, titleStyle).width + 14.dp + minOf(sizeOf(value.toString(), valueStyle).width, valueMax) <= words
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
    busy: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focusManager = LocalFocusManager.current
    Row(
        modifier
            .fillMaxWidth()
            .height(44.dp)
            .background(colors.muted, TroupeRadii.XlShape)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (busy) {
            TroupeSpinner(Modifier.semantics { contentDescription = "Searching" }, size = 16.dp)
        } else {
            Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        }
        WordsField(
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
            keyboardActions = KeyboardActions(onSearch = { focusManager.clearFocus() }),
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
