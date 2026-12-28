package dev.usetroupe.android.core.design

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.selection.triStateToggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.text.modifiers.TextAutoSizeLayoutScope
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt

/**
 * On or off, 44x26 with a 48dp target. [label] is what it turns on, for a screen reader.
 *
 * In a row that is one switch as a whole, use `SheetSwitchRow`. Next to a row that also opens
 * something, put it in the row's `end`.
 */
@Composable
fun TroupeSwitch(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier
            .toggleable(
                value = checked,
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = onCheckedChange,
            )
            .semantics { contentDescription = label },
    ) {
        SwitchTrack(checked, enabled, interaction)
    }
}

/** The drawing of a switch, for a row that is the switch itself. The thumb gets wider under the finger. */
@Composable
fun SwitchTrack(checked: Boolean, enabled: Boolean, interaction: InteractionSource) {
    val colors = TroupeTheme.colors
    val pressed by interaction.collectIsPressedAsState()
    val spec: AnimationSpec<Dp> = if (TroupeTheme.reducedMotion) snap() else tween(TroupeDurations.SWITCH, easing = TroupeEasing.Out)
    val width by animateDpAsState(if (pressed && enabled) 24.dp else 20.dp, spec, label = "switch-thumb-width")
    val x by animateDpAsState(if (!checked) 3.dp else if (pressed && enabled) 17.dp else 21.dp, spec, label = "switch-thumb")
    val track = when {
        !enabled -> if (checked) colors.switchTrackOnDisabled else colors.switchTrackOffDisabled
        checked -> colors.switchTrackOn
        else -> colors.switchTrackOff
    }
    val thumb = when {
        !enabled -> if (checked) colors.switchThumbOnDisabled else colors.switchThumbOffDisabled
        checked -> colors.switchThumbOn
        else -> colors.switchThumbOff
    }
    Box(Modifier.size(44.dp, 26.dp).background(track, TroupeRadii.Full)) {
        Box(Modifier.offset(x = x, y = 3.dp).size(width, 20.dp).troupeShadow(TroupeTheme.shadows.control, TroupeRadii.Full, fill = thumb))
    }
}

private val TickShape = RoundedCornerShape(6.dp)

/**
 * Picks one of many, like the files of a commit: 20dp in neutral ink, 48dp to touch. A pick-one list
 * never gets one. [label] says what it picks ("settings.tsx in the commit"). [partial] is ticked for a
 * part only and draws a dash.
 */
@Composable
fun TickBox(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    partial: Boolean = false,
) {
    val colors = TroupeTheme.colors
    Box(
        modifier
            .size(TroupeTouch.Target)
            .triStateToggleable(
                state = if (partial) ToggleableState.Indeterminate else ToggleableState(checked),
                interactionSource = null,
                indication = null,
                enabled = enabled,
                role = Role.Checkbox,
                onClick = { onCheckedChange(!checked) },
            )
            .semantics { contentDescription = label }
            .alpha(if (enabled) 1f else 0.5f),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(20.dp)
                .then(
                    if (checked) Modifier.background(colors.foreground, TickShape) else Modifier.border(1.5.dp, colors.mutedForeground, TickShape),
                ),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) Icon(if (partial) TroupeIcons.Minus else TroupeIcons.Check, contentDescription = null, tint = colors.background, modifier = Modifier.size(14.dp))
        }
    }
}

/** The largest size, from 14 down to 9sp, that fits without breaking a word in two. */
private data object WholeWords : TextAutoSize {
    override fun TextAutoSizeLayoutScope.getFontSize(constraints: Constraints, text: AnnotatedString): TextUnit =
        generateSequence(14f) { it - 0.5f }.takeWhile { it > 9f }.map { it.sp }.firstOrNull { size ->
            val drawn = performLayout(constraints, text, size)
            !drawn.hasVisualOverflow && (0 until drawn.lineCount - 1).all { text[drawn.getLineEnd(it) - 1].isWhitespace() }
        } ?: 9.sp
}

/** One choice of a [Segment]. [count] follows the word, muted ("Changes 6"). */
@Immutable
data class SegmentOption<T>(val value: T, val label: String, val count: Int? = null)

/**
 * Pick one of two to four short words. The picked one is the neutral keycap, which slides to the next.
 * Words get smaller before they are cut. With [wrap], for options of a few words each, they go on a
 * second line at a large text size. [label] names the choice for a screen reader ("Effort").
 */
@Composable
fun <T> Segment(
    options: List<SegmentOption<T>>,
    selected: T,
    onSelect: (T) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    wrap: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val twoLines = wrap && LocalDensity.current.fontScale > 1.3f
    val index = options.indexOfFirst { it.value == selected }
    val at = animateFloatAsState(
        index.coerceAtLeast(0).toFloat(),
        if (TroupeTheme.reducedMotion) snap() else tween(TroupeDurations.SEGMENT, easing = TroupeEasing.Out),
        label = "segment",
    )
    // A segment does not get wider with the text size, so a long word may shrink back to what fits.
    val smallest = with(LocalDensity.current) { 9.dp.toSp() }
    Box(
        modifier
            .fillMaxWidth()
            .semantics { contentDescription = label }
            .alpha(if (enabled) 1f else 0.5f)
            .background(colors.muted, TroupeRadii.SegmentShape)
            .padding(3.dp),
    ) {
        if (index >= 0) {
            Box(
                Modifier
                    .matchParentSize()
                    .layout { measurable, constraints ->
                        val step = constraints.maxWidth.toFloat() / options.size
                        val key = measurable.measure(Constraints.fixed(step.roundToInt(), constraints.maxHeight))
                        layout(constraints.maxWidth, constraints.maxHeight) { key.placeRelative((step * at.value).roundToInt(), 0) }
                    }
                    .keycap(TroupeRadii.TileShape, raised = true),
            )
        }
        Row(Modifier.selectableGroup(), verticalAlignment = Alignment.CenterVertically) {
            options.forEachIndexed { i, option ->
                Box(
                    Modifier
                        .weight(1f)
                        .heightIn(min = 38.dp)
                        .selectable(
                            selected = i == index,
                            interactionSource = null,
                            indication = null,
                            enabled = enabled,
                            role = Role.Tab,
                            onClick = { onSelect(option.value) },
                        )
                        .padding(horizontal = 4.dp, vertical = 9.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    BasicText(
                        text = buildAnnotatedString {
                            append(option.label)
                            option.count?.let { withStyle(SpanStyle(color = colors.mutedForeground)) { append("  $it") } }
                        },
                        style = TroupeTheme.typography.control.copy(
                            color = if (i == index) colors.foreground else colors.mutedForeground,
                            textAlign = TextAlign.Center,
                        ),
                        maxLines = if (twoLines) 2 else 1,
                        softWrap = twoLines,
                        autoSize = if (twoLines) WholeWords else TextAutoSize.StepBased(minFontSize = smallest, maxFontSize = 14.sp, stepSize = 0.5.sp),
                    )
                }
            }
        }
    }
}

/**
 * How much of a limit is used, 6dp high. The words over it carry the number; [label] is for a screen
 * reader. [warn] turns it `warning` when the limit is close, and the words say so too.
 */
@Composable
fun UsageBar(fraction: Float, label: String, modifier: Modifier = Modifier, warn: Boolean = false) {
    val colors = TroupeTheme.colors
    val part = fraction.coerceIn(0f, 1f)
    Box(
        modifier
            .fillMaxWidth()
            .height(6.dp)
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(part, 0f..1f)
            }
            .clip(TroupeRadii.Full)
            .background(colors.mutedForeground.copy(alpha = 0.24f)),
    ) {
        Box(
            Modifier
                .fillMaxWidth(part)
                .fillMaxHeight()
                .background(if (warn) colors.warning else colors.secondaryForeground, TroupeRadii.Full),
        )
    }
}
