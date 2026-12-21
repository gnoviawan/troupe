package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/** A label ending in `(Recommended)` loses the suffix and gains the quiet word (`question-panel.tsx:43-49`). */
fun splitRecommended(label: String): Pair<String, Boolean> {
    val match = Regex("""\s*\(recommended\)\s*$""", RegexOption.IGNORE_CASE).find(label) ?: return label to false
    return label.substring(0, match.range.first) to true
}

/** The answer button: Next until the last step, then Send answer (Send answers for several). */
fun questionPrimaryLabel(question: AgentQuestion): String {
    if (question.index < question.steps.lastIndex) return "Next"
    return if (question.steps.count { it.answered } > 1) "Send answers" else "Send answer"
}

/** The header line: "Question 2 of 3" on a stepper, "Question" for one. */
fun questionHeader(question: AgentQuestion): String =
    if (question.steps.size > 1) "Question ${question.index + 1} of ${question.steps.size}" else "Question"

/** The hidden card's bar: "1 question waiting", "3 questions waiting". */
fun questionWaiting(question: AgentQuestion): String {
    val open = question.steps.count { !it.answered }.coerceAtLeast(1)
    return if (open == 1) "1 question waiting" else "$open questions waiting"
}

/** The footer's status line: `{n} selected` on a multi step, `{n} skipped` on the last step. */
fun questionStatus(question: AgentQuestion): String? {
    val step = question.steps.getOrNull(question.index) ?: return null
    if (step.multiSelect && step.selected.isNotEmpty()) return "${step.selected.size} selected"
    val skipped = question.steps.count { it.skipped }
    if (question.index == question.steps.lastIndex && skipped > 0) return "$skipped skipped"
    return null
}

/**
 * The question card above the composer (mockup `c-question`): the step line and a hide chevron,
 * the question, numbered options (the pick gets the neutral keycap and a solid number tile, no
 * tick), "Answer in my own words", then "Skip question" far from "Send answer". Hidden, it is a
 * one-line bar. The composer stays usable below it.
 */
@Composable
internal fun QuestionPanel(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("question-card")
            .decisionChrome()
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        if (question.minimized) MinimizedQuestion(question, onEvent) else ExpandedQuestion(question, onEvent)
    }
}

@Composable
private fun ExpandedQuestion(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val step = question.steps.getOrNull(question.index) ?: return
    Column(Modifier.padding(start = 8.dp, end = 8.dp, top = 6.dp, bottom = 10.dp)) {
        Row(Modifier.fillMaxWidth().padding(start = 6.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(questionHeader(question), style = type.caption, color = colors.mutedForeground, modifier = Modifier.weight(1f))
            SmallIconAction(
                TroupeIcons.ChevronDown,
                "Hide question",
                onClick = { onEvent(QuestionEvent.Minimize(true)) },
                box = 40.dp,
                iconSize = 20.dp,
                tint = colors.secondaryForeground,
            )
        }
        val screen = LocalConfiguration.current.screenHeightDp.dp
        val maxBody = min(min(screen * 0.5f, 440.dp), maxOf(160.dp, screen - 220.dp))
        Column(Modifier.heightIn(max = maxBody).verticalScroll(rememberScrollState())) {
            step.eyebrow?.takeIf { it != step.heading }?.let {
                Text(it, style = type.caption, color = colors.mutedForeground, modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp))
            }
            Text(
                step.heading,
                style = type.field.copy(lineHeight = 22.sp),
                fontWeight = FontWeight.Medium,
                color = colors.foreground,
                modifier = Modifier.padding(start = 6.dp, end = 6.dp, bottom = 10.dp).semantics { heading() },
            )
            step.note?.let {
                Text(it, style = type.row, color = colors.mutedForeground, modifier = Modifier.padding(start = 6.dp, end = 6.dp, bottom = 8.dp))
            }
            if (step.multiSelect) {
                Text("Select all that apply.", style = type.caption, color = colors.mutedForeground, modifier = Modifier.padding(start = 6.dp, bottom = 6.dp))
            }
            if (step.options.isEmpty() && !step.allowFreeText) {
                Text("The agent gave no options.", style = type.row, color = colors.mutedForeground, modifier = Modifier.padding(6.dp))
            }
            step.options.forEachIndexed { i, option ->
                OptionRow(
                    number = i + 1,
                    option = option,
                    selected = option.value in step.selected,
                    multi = step.multiSelect,
                    onClick = { onEvent(QuestionEvent.Pick(option.value)) },
                )
            }
            if (step.allowFreeText) {
                OwnWordsRow(key = question.requestId + question.index, text = step.otherText, onText = { onEvent(QuestionEvent.OtherTextChanged(it)) })
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(top = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ComposerButton(
                onClick = { onEvent(question.skipEvent()) },
                style = ComposerButtonStyle.Ghost,
                height = 44.dp,
                horizontalPadding = 12.dp,
                shape = RoundedCornerShape(10.dp),
                enabled = !question.submitting,
                contentColor = colors.foreground,
            ) { ButtonLabel("Skip question") }
            Spacer(Modifier.weight(1f))
            questionStatus(question)?.let { Text(it, style = type.caption, color = colors.mutedForeground) }
            val last = question.index >= question.steps.lastIndex
            ComposerButton(
                onClick = { onEvent(if (last) QuestionEvent.Submit else QuestionEvent.Next) },
                style = ComposerButtonStyle.Primary,
                height = 44.dp,
                horizontalPadding = 18.dp,
                shape = RoundedCornerShape(12.dp),
                enabled = if (last) question.canAnswer() else step.answered && !question.submitting,
            ) { ButtonLabel(questionPrimaryLabel(question)) }
        }
    }
}

/** The number tile: 24dp, radius 7; solid `foreground` with `background` ink when picked. */
@Composable
private fun NumberTile(selected: Boolean, content: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .padding(top = 1.dp)
            .size(24.dp)
            .background(if (selected) colors.foreground else colors.muted, RoundedCornerShape(7.dp)),
        contentAlignment = Alignment.Center,
    ) { content() }
}

private val OptionShape = RoundedCornerShape(13.dp)

/**
 * An option: 52dp min, radius 13, padding 9 / 12, gap 12. The pick is the neutral keycap
 * (`keycap-fill`, the keycap shadow and a hairline edge). Multi-select rows end in a tick box.
 */
@Composable
private fun OptionRow(number: Int, option: QuestionOption, selected: Boolean, multi: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val pressFill by animateColorAsState(
        if (pressed && !selected) colors.foreground.copy(alpha = 0.06f) else Color.Transparent,
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "question-option",
    )
    val (label, recommended) = splitRecommended(option.label)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .then(
                if (selected) {
                    Modifier
                        .troupeShadow(TroupeTheme.shadows.keycap, OptionShape, fill = colors.keycapFill)
                        .border(TroupeHairline.Thin, colors.border, OptionShape)
                } else {
                    Modifier.background(pressFill, OptionShape)
                },
            )
            .clickable(interactionSource = interaction, indication = null, role = if (multi) Role.Checkbox else Role.RadioButton, onClick = onClick)
            .semantics { this.selected = selected }
            .padding(horizontal = 12.dp, vertical = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        NumberTile(selected) {
            Text(
                "$number",
                style = type.caption.copy(fontSize = 12.sp, lineHeight = 16.sp),
                fontWeight = FontWeight.SemiBold,
                color = if (selected) colors.background else colors.mutedForeground,
            )
        }
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(label, style = type.row.copy(fontSize = 15.sp, lineHeight = 21.sp), fontWeight = FontWeight.Medium, color = colors.foreground)
                if (recommended) {
                    Text("Recommended", style = type.caption.copy(fontSize = 12.sp, lineHeight = 16.sp), color = colors.mutedForeground)
                }
            }
            option.description?.let {
                Text(it, style = type.caption.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground)
            }
        }
        if (multi) TickBox(selected)
    }
}

/** Multi-select only: a radius-5 box with a foreground tick when picked. */
@Composable
private fun TickBox(selected: Boolean) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(5.dp)
    Box(
        Modifier
            .padding(top = 3.dp)
            .size(18.dp)
            .background(if (selected) colors.foreground else Color.Transparent, shape)
            .border(1.5.dp, if (selected) colors.foreground else colors.foreground.copy(alpha = 0.2f), shape),
        contentAlignment = Alignment.Center,
    ) {
        if (selected) Icon(TroupeIcons.Check, contentDescription = null, tint = colors.background, modifier = Modifier.size(12.dp))
    }
}

/** "Answer in my own words": a full row with a pencil tile that opens a text field in place. */
@Composable
private fun OwnWordsRow(key: String, text: String, onText: (String) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    var open by rememberSaveable(key) { mutableStateOf(text.isNotEmpty()) }
    val focus = remember { FocusRequester() }
    val selected = text.isNotBlank()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .then(
                if (selected) {
                    Modifier
                        .troupeShadow(TroupeTheme.shadows.keycap, OptionShape, fill = colors.keycapFill)
                        .border(TroupeHairline.Thin, colors.border, OptionShape)
                } else {
                    Modifier
                },
            )
            .clickable(interactionSource = null, indication = null, role = Role.Button, enabled = !open) { open = true }
            .padding(horizontal = 12.dp, vertical = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        NumberTile(selected) {
            Icon(TroupeIcons.Edit, contentDescription = null, tint = if (selected) colors.background else colors.mutedForeground, modifier = Modifier.size(14.dp))
        }
        if (!open) {
            Text("Answer in my own words", style = type.row.copy(fontSize = 15.sp, lineHeight = 21.sp), color = colors.secondaryForeground, modifier = Modifier.weight(1f))
        } else {
            LaunchedEffect(Unit) { if (text.isEmpty()) focus.requestFocus() }
            val style = type.field.copy(color = colors.foreground, lineHeight = 21.sp)
            BasicTextField(
                value = text,
                onValueChange = onText,
                textStyle = style,
                cursorBrush = SolidColor(colors.foreground),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                modifier = Modifier.weight(1f).focusRequester(focus).semantics { contentDescription = "Your own answer" },
                decorationBox = { inner ->
                    Box(contentAlignment = Alignment.CenterStart) {
                        if (text.isEmpty()) Text("Type your answer", style = style.copy(color = colors.mutedForeground))
                        inner()
                    }
                },
            )
        }
    }
}

/** The hidden card: "1 question waiting" and Answer, one 52dp line. */
@Composable
private fun MinimizedQuestion(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clickable(interactionSource = null, indication = null, role = Role.Button) { onEvent(QuestionEvent.Minimize(false)) }
            .padding(start = 14.dp, end = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(6.dp).background(colors.warning, RoundedCornerShape(3.dp)))
        Text(questionWaiting(question), style = TroupeTheme.typography.row, fontWeight = FontWeight.Medium, color = colors.foreground, modifier = Modifier.weight(1f))
        ComposerButton(
            onClick = { onEvent(QuestionEvent.Minimize(false)) },
            style = ComposerButtonStyle.Secondary,
            height = 40.dp,
            horizontalPadding = 14.dp,
            shape = RoundedCornerShape(10.dp),
        ) { ButtonLabel("Answer") }
    }
}
