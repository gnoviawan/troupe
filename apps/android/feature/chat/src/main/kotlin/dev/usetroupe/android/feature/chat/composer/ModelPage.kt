package dev.usetroupe.android.feature.chat.composer

import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SwitchTrack
import dev.usetroupe.android.core.design.ToastClock
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.mirrorInRtl
import dev.usetroupe.android.core.design.pressFill
import kotlinx.coroutines.delay

/** A choice of at most this many short values stands open at the end of its line. */
private const val SHORT_CHOICE = 3

/** How long "nothing to set" stands before the sheet goes by itself: long enough to read, longer for who asked their phone for more time. */
private const val NOTHING_MS = 900L

private const val WAIT_SWEEP_MS = 1_100

/** Five rows is what most models have, so the answer seldom moves what stands under them. */
private val WaitingWords = listOf(72.dp, 96.dp, 56.dp, 96.dp, 72.dp)

/** How much ink a word has that is not there yet, and where the light stands on it. */
private const val QUIET = 0.09f
private const val QUIET_LIT = 0.13f

/** What is left of the ink away from the light and in it. */
private val WaitingLight = listOf(Color.Black.copy(alpha = 0.54f), Color.Black, Color.Black.copy(alpha = 0.54f))

/** The height of a line of the sheet, for one line of [text] and what goes round it. */
@Composable
internal fun lineHeight(text: Int = 21, round: Dp = 12.dp, least: Dp = 48.dp): Dp = (with(LocalDensity.current) { text.sp.toDp() } + round).coerceAtLeast(least)

/**
 * What the picked model can be set to, in lines: every level of its effort, then its other settings.
 *
 * @param touches how often the sheet was touched so far: while nobody does, "nothing to set" closes it
 * @param onLevel a level was tapped, also the one that is set
 */
@Composable
internal fun ModelPage(picker: ModelPickerState, touches: Int, onEvent: (ModelPickerEvent) -> Unit, onLevel: (option: AgentOption.Choice, value: String) -> Unit) {
    when (val settings = picker.settings) {
        is ModelSettings.Offered -> Settings(settings, picker.enabled, onEvent, onLevel)
        ModelSettings.Asking -> {
            EffortLabel()
            WaitingRows("Asking ${picker.agentName} for the levels")
        }
        ModelSettings.None -> {
            EffortLabel()
            RowNote(noLevels(picker), Modifier.padding(top = 6.dp).testTag("picker-nothing"))
            CloseSoon(picker, noLevels(picker), touches) { onEvent(ModelPickerEvent.Close) }
        }
        is ModelSettings.Unknown -> {
            EffortLabel()
            RowNote(settings.detail ?: "${picker.agentName} could not be asked.", Modifier.padding(top = 6.dp))
            if (settings.canRetry) {
                TroupeButton(
                    "Try again",
                    onClick = { onEvent(ModelPickerEvent.AskSettings) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.PhoneSmall,
                    enabled = picker.enabled,
                    modifier = Modifier.padding(start = 12.dp, top = 6.dp).testTag("picker-settings-retry"),
                )
            }
        }
    }
}

@Composable
private fun CloseSoon(picker: ModelPickerState, words: String, touches: Int, close: () -> Unit) {
    val before = remember { touches }
    val now by rememberUpdatedState(picker)
    val timeouts = LocalAccessibilityManager.current
    val context = LocalContext.current
    val reader = remember(context) { context.getSystemService(AccessibilityManager::class.java) }
    LaunchedEffect(touches) {
        if (touches != before) return@LaunchedEffect
        if (reader?.isTouchExplorationEnabled == true) delay(ToastClock.readingMs(words))
        delay(timeouts?.calculateRecommendedTimeoutMillis(NOTHING_MS, containsText = true) ?: NOTHING_MS)
        if (now.path.lastOrNull() == ModelSheetRoute.Model) close()
    }
}

/** The levels and the other settings of [settings]. */
@Composable
internal fun Settings(settings: ModelSettings.Offered, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit, onLevel: (AgentOption.Choice, String) -> Unit) {
    settings.effort?.let { effort ->
        EffortLabel()
        effort.choices.forEach { level ->
            PickLine(
                title = level.name,
                about = level.description,
                picked = level.value == effort.value,
                enabled = enabled && !level.unavailable,
                onClick = { onLevel(effort, level.value) },
                modifier = Modifier.testTag("picker-choice-${level.value}"),
            )
        }
        Spacer(Modifier.height(8.dp))
    }
    settings.otherSettings.forEach { SettingLine(it, enabled, onEvent) }
}

@Composable
private fun EffortLabel() = Text(
    "Effort",
    style = TroupeTheme.typography.sectionLabel,
    color = TroupeTheme.colors.mutedForeground,
    modifier = Modifier.padding(start = 12.dp, end = 12.dp, bottom = 6.dp).semantics { heading() },
)

/** The place of the levels while they are asked for: a quiet light goes through it, and nothing can be tapped. */
@Composable
private fun WaitingRows(label: String) {
    val sweep = if (TroupeTheme.reducedMotion) {
        null
    } else {
        rememberInfiniteTransition(label = "waiting-rows").animateFloat(-0.6f, 1f, infiniteRepeatable(tween(WAIT_SWEEP_MS, easing = LinearEasing)), label = "waiting-sweep")
    }
    Column(
        Modifier
            .testTag("picker-asking")
            .fillMaxWidth()
            .semantics { contentDescription = label }
            .graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
            .drawWithContent {
                drawContent()
                val from = size.width * (sweep?.value ?: return@drawWithContent)
                drawRect(Brush.horizontalGradient(WaitingLight, startX = from, endX = from + size.width * 0.6f), blendMode = BlendMode.DstIn)
            },
    ) {
        WaitingWords.forEach { QuietRow(it, if (sweep == null) QUIET else QUIET_LIT) }
    }
}

/** A row whose words are not there yet. `skeleton` is made for the page: on a dark sheet nobody sees it. */
@Composable
internal fun QuietRow(width: Dp, ink: Float = QUIET) = Box(Modifier.heightIn(min = lineHeight()).padding(horizontal = 12.dp), contentAlignment = Alignment.CenterStart) {
    Box(Modifier.size(width, 12.dp).background(TroupeTheme.colors.foreground.copy(alpha = ink), TroupeRadii.SmShape))
}

/** A setting on a line: a switch, a few short values side by side, or its value and the way to all of them. */
@Composable
private fun SettingLine(option: AgentOption, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    when (option) {
        is AgentOption.Toggle -> SwitchLine(option, enabled) { onEvent(ModelPickerEvent.ToggleOption(option.id, it)) }
        is AgentOption.Choice -> BoxWithConstraints(Modifier.fillMaxWidth()) {
            val words = with(LocalDensity.current) {
                rememberTextMeasurer().measure(option.label, TroupeTheme.typography.listTitle, softWrap = false, maxLines = 1).size.width.toDp()
            }
            val short = option.choices.size in 2..SHORT_CHOICE && option.choices.none { it.unavailable } && 12.dp + words + 12.dp + wordTrackWidth(option.choices) <= maxWidth
            if (short) {
                Line(Modifier) {
                    LineTitle(option.label, Modifier.weight(1f))
                    WordTrack(
                        option.label,
                        option.choices,
                        option.value,
                        onSelect = { if (it != option.value) onEvent(ModelPickerEvent.SetOption(option.id, it)) },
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
            .padding(end = 8.dp),
    ) {
        LineTitle(title, Modifier)
        Text(value, style = TroupeTheme.typography.listSecond.copy(textAlign = TextAlign.End), color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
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
