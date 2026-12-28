package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.SwitchTrack
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.mirrorInRtl
import dev.usetroupe.android.core.design.pressFill

/** A choice of at most this many short values stands open at the end of its line. */
private const val SHORT_CHOICE = 3

/** The height of a line of the sheet, for one line of [text] and what goes round it. */
@Composable
internal fun lineHeight(text: Int = 21, round: Dp = 12.dp, least: Dp = 48.dp): Dp = (with(LocalDensity.current) { text.sp.toDp() } + round).coerceAtLeast(least)

private val PartTop = 10.dp
private val PartTopOverLine = 6.dp
private val LabelGap = 6.dp
private val LineGap = 8.dp
private val LeastValue = 72.dp

/** What is free over the first line of [ModelSettingsPart]. */
internal fun settingsPartTop(others: Boolean): Dp = if (others) PartTopOverLine else PartTop

/** How much [ModelSettingsPart] takes, with a line for the other settings or without one, and with the context over it. */
@Composable
internal fun settingsPartHeight(others: Boolean, context: Boolean, bottom: Dp): Dp =
    settingsPartTop(others) + (if (others) lineHeight() + LineGap else 0.dp) + lineHeight(text = 18, round = LabelGap, least = 24.dp) + trackHeight(TrackSize.Full) + bottom +
        if (context) lineHeight(text = 40, least = 52.dp) else 0.dp

/**
 * What the picked model can be set to. The effort comes last and always takes the same room, whatever there is to
 * say about it, so it has one place for every agent and model. It needs nothing of the list over it.
 *
 * @param others the settings besides the effort; while the model is [ModelSettings.Asking] those of the one before, to look at
 * @param line keeps the line of the other settings, also while there are none
 * @param over a line of the sheet's own above it all
 */
@Composable
internal fun ModelSettingsPart(
    picker: ModelPickerState,
    onEvent: (ModelPickerEvent) -> Unit,
    onEffort: (option: AgentOption.Choice, value: String) -> Unit,
    others: List<AgentOption>,
    line: Boolean,
    modifier: Modifier = Modifier,
    over: (@Composable () -> Unit)? = null,
) {
    Column(modifier.fillMaxWidth().padding(top = settingsPartTop(line))) {
        over?.invoke()
        if (line) {
            Box(Modifier.fillMaxWidth().padding(bottom = LineGap).heightIn(min = lineHeight())) { OthersLine(others, picker.enabled && picker.settings != ModelSettings.Asking, onEvent) }
        }
        Text(
            "Effort",
            style = TroupeTheme.typography.sectionLabel,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.padding(start = 12.dp, bottom = LabelGap).clearAndSetSemantics {},
        )
        EffortTrack(picker, onEvent, onEffort)
    }
}

@Composable
private fun EffortTrack(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit, onEffort: (AgentOption.Choice, String) -> Unit) {
    val settings = picker.settings
    val effort = (settings as? ModelSettings.Offered)?.effort
    val place = Modifier.fillMaxWidth().testTag("picker-effort")
    when {
        settings == ModelSettings.Asking -> WaitingTrack("Effort. Asking ${picker.agentName}", place)
        // Another model starts with its own word picked, so nothing slides to it.
        effort != null -> key((picker.models as? ModelListState.Loaded)?.currentModelId) {
            Box(place) {
                WordTrack("Effort", effort.choices, effort.value, onSelect = { onEffort(effort, it) }, enabled = picker.enabled, modifier = Modifier.fillMaxWidth().testTag("picker-segment-${effort.id}"))
            }
        }
        else -> SayingTrack(
            noLevels(picker),
            place,
            action = if (settings is ModelSettings.Unknown && settings.canRetry) ({ Retry(picker.enabled) { onEvent(ModelPickerEvent.AskSettings) } }) else null,
        )
    }
}

@Composable
private fun Retry(enabled: Boolean, onClick: () -> Unit) {
    Box(
        Modifier
            .testTag("picker-settings-retry")
            .heightIn(min = 44.dp)
            .clip(TroupeRadii.SegmentShape)
            .clickable(interactionSource = null, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .pressFill(enabled)
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text("Try again", style = TroupeTheme.typography.control, color = if (enabled) TroupeTheme.colors.foreground else TroupeTheme.colors.disabledForeground, maxLines = 1)
    }
}

/** One other setting stands here itself; more of them are behind it. */
@Composable
private fun OthersLine(others: List<AgentOption>, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    when (others.size) {
        0 -> Unit
        1 -> SettingLine(others.single(), enabled, onEvent)
        else -> ValueLine("More settings", settingsSummary(others), enabled, Modifier.testTag("picker-more-settings")) { onEvent(ModelPickerEvent.OpenSettings) }
    }
}

/** A setting on a line: a switch, a few short values side by side, or its value and the way to all of them. */
@Composable
internal fun SettingLine(option: AgentOption, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    when (option) {
        is AgentOption.Toggle -> SwitchLine(option, enabled) { onEvent(ModelPickerEvent.ToggleOption(option.id, it)) }
        is AgentOption.Choice -> BoxWithConstraints(Modifier.fillMaxWidth()) {
            val words = with(LocalDensity.current) {
                rememberTextMeasurer().measure(option.label, TroupeTheme.typography.listTitle, softWrap = false, maxLines = 1).size.width.toDp()
            }
            val short = option.choices.size in 2..SHORT_CHOICE && option.choices.none { it.unavailable } &&
                12.dp + words + 12.dp + smallTrackWidth(option.choices) <= maxWidth
            if (short) {
                Line(Modifier) {
                    LineTitle(option.label, Modifier.weight(1f))
                    WordTrack(
                        option.label,
                        option.choices,
                        option.value,
                        onSelect = { if (it != option.value) onEvent(ModelPickerEvent.SetOption(option.id, it)) },
                        size = TrackSize.Small,
                        enabled = enabled,
                        modifier = Modifier.testTag("picker-segment-${option.id}"),
                    )
                }
            } else {
                ValueLine(option.label, option.current?.name ?: option.value, enabled, Modifier.testTag("picker-option-${option.id}")) { onEvent(ModelPickerEvent.OpenOption(option.id)) }
            }
        }
    }
}

@Composable
private fun SwitchLine(option: AgentOption.Toggle, enabled: Boolean, onChange: (Boolean) -> Unit) {
    val touch = remember { MutableInteractionSource() }
    Line(
        Modifier
            .testTag("picker-toggle-${option.id}")
            .clip(TroupeRadii.ButtonShape)
            .toggleable(option.checked, interactionSource = touch, indication = null, enabled = enabled, role = Role.Switch, onValueChange = onChange)
            .pressFill(enabled)
            .padding(end = 8.dp),
    ) {
        LineTitle(option.label, Modifier.weight(1f))
        SwitchTrack(option.checked, enabled, touch)
    }
}

@Composable
private fun ValueLine(title: String, value: String, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    Line(
        modifier
            .clip(TroupeRadii.ButtonShape)
            .clickable(interactionSource = null, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .pressFill(enabled)
            .padding(end = 4.dp),
    ) {
        LineTitle(title, Modifier)
        BoxWithConstraints(Modifier.weight(1f), contentAlignment = Alignment.CenterEnd) {
            // One letter and three dots say nothing.
            if (maxWidth >= LeastValue) Text(value, style = TroupeTheme.typography.listSecond.copy(textAlign = TextAlign.End), color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp).mirrorInRtl())
    }
}

@Composable
private fun Line(modifier: Modifier, content: @Composable RowScope.() -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = lineHeight()).then(modifier).padding(start = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
    content = content,
)

@Composable
private fun LineTitle(text: String, modifier: Modifier) =
    Text(text, style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Normal), color = TroupeTheme.colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = modifier)
