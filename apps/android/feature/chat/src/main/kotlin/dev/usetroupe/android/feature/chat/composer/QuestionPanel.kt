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
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/** A label ending in `(Recommended)` loses the suffix and gains the quiet word (`question-panel.tsx:43-49`). */
fun splitRecommended(label: String): Pair<String, Boolean> {
    val match = Regex("""\s*\(recommended\)\s*$""", RegexOption.IGNORE_CASE).find(label) ?: return label to false
    return label.substring(0, match.range.first) to true
}

/** The one primary (v2 `D2`): Next until the last step, then Answer. */
fun questionPrimaryLabel(question: AgentQuestion): String =
    if (question.index < question.steps.lastIndex) "Next" else "Answer"

/** The stepper's words, "1 of 2"; null for a lone question, which has no stepper. */
fun questionStepLabel(question: AgentQuestion): String? =
    if (question.steps.size > 1) "${question.index + 1} of ${question.steps.size}" else null

/**
 * The composer's Send while a question waits: [text] becomes the current step's own-words answer.
 * Null when the step takes no free text (the Send then goes out as a message). [submit] is true on
 * the last step, so the answers go to the host; otherwise the card moves to the next step.
 */
fun AgentQuestion.answerInOwnWords(text: String): OwnWordsAnswer? {
    val step = steps.getOrNull(index) ?: return null
    if (!step.allowFreeText || text.isBlank() || submitting) return null
    val typed = reduce(QuestionEvent.OtherTextChanged(text.trim()))
    val last = index >= steps.lastIndex
    return OwnWordsAnswer(if (last) typed else typed.reduce(QuestionEvent.Next), submit = last)
}

/** What [answerInOwnWords] leaves: the question with the typed answer, and whether to submit it. */
data class OwnWordsAnswer(val question: AgentQuestion, val submit: Boolean)

/** The footer's status line: `{n} selected` on a multi step, `{n} skipped` on the last step. */
fun questionStatus(question: AgentQuestion): String? {
    val step = question.steps.getOrNull(question.index) ?: return null
    if (step.multiSelect && step.selected.isNotEmpty()) return "${step.selected.size} selected"
    val skipped = question.steps.count { it.skipped }
    if (question.index == question.steps.lastIndex && skipped > 0) return "$skipped skipped"
    return null
}

/**
 * The question card (v2 `D2`): a stepper ("1 of 2") with Skip at its end, the question, pick-one
 * rows that fill `foreground` 10% when picked (no tick, a one-line hint each, "Recommended" as a
 * quiet word), "Answer in my own words" that hands over to the composer, then Next or Answer as
 * the one primary. [onOwnWords] focuses the composer; its Send answers the question.
 */
@Composable
internal fun QuestionPanel(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit, onOwnWords: () -> Unit = {}) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val step = question.steps.getOrNull(question.index) ?: return
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("question-card")
            .decisionChrome()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 8.dp, end = 8.dp, top = 6.dp, bottom = 14.dp),
    ) {
        Row(Modifier.fillMaxWidth().padding(start = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            questionStepLabel(question)?.let { label -> Stepper(question.steps.size, question.index, label) }
            Spacer(Modifier.weight(1f))
            ComposerButton(
                onClick = { onEvent(question.skipEvent()) },
                style = ComposerButtonStyle.Quiet,
                height = 40.dp,
                horizontalPadding = 10.dp,
                shape = RoundedCornerShape(10.dp),
                enabled = !question.submitting,
            ) { ButtonLabel("Skip") }
        }
        val screen = LocalConfiguration.current.screenHeightDp.dp
        val maxBody = min(min(screen * 0.5f, 440.dp), maxOf(160.dp, screen - 220.dp))
        Column(Modifier.heightIn(max = maxBody).verticalScroll(rememberScrollState())) {
            step.eyebrow?.takeIf { it != step.heading }?.let {
                Text(it, style = type.caption, color = colors.mutedForeground, modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp))
            }
            Text(
                step.heading,
                style = type.row.copy(fontSize = 15.sp, lineHeight = 22.sp),
                fontWeight = FontWeight.Medium,
                color = colors.foreground,
                modifier = Modifier.padding(start = 6.dp, end = 6.dp, top = 2.dp, bottom = 8.dp).semantics { heading() },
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
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                step.options.forEach { option ->
                    OptionRow(
                        option = option,
                        selected = option.value in step.selected,
                        multi = step.multiSelect,
                        onClick = { onEvent(QuestionEvent.Pick(option.value)) },
                    )
                }
                if (step.allowFreeText) OwnWordsRow(typed = step.otherText, onClick = onOwnWords)
            }
        }
        questionStatus(question)?.let {
            Text(it, style = type.caption, color = colors.mutedForeground, modifier = Modifier.padding(start = 6.dp, top = 8.dp))
        }
        val last = question.index >= question.steps.lastIndex
        ComposerButton(
            onClick = { onEvent(if (last) QuestionEvent.Submit else QuestionEvent.Next) },
            style = ComposerButtonStyle.Primary,
            height = 44.dp,
            horizontalPadding = 18.dp,
            shape = RoundedCornerShape(12.dp),
            enabled = if (last) question.canAnswer() else step.answered && !question.submitting,
            modifier = Modifier.fillMaxWidth().padding(start = 6.dp, end = 6.dp, top = 10.dp),
        ) { ButtonLabel(questionPrimaryLabel(question)) }
    }
}

/** v2 `.qstep`: one 18x3 dash per step (the current one `foreground`, the rest `border`), then "1 of 2". */
@Composable
private fun Stepper(count: Int, index: Int, label: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.semantics(mergeDescendants = true) { contentDescription = "Question $label" },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        repeat(count) { i ->
            Box(Modifier.width(18.dp).height(3.dp).background(if (i == index) colors.foreground else colors.border, RoundedCornerShape(2.dp)))
        }
        Text(label, style = TroupeTheme.typography.caption.copy(fontSize = 13.sp), color = colors.mutedForeground, modifier = Modifier.padding(start = 2.dp))
    }
}

private val OptionShape = RoundedCornerShape(12.dp)

/**
 * A pick-one row (v2 `.opt`): 48dp min, radius 12, padding 12. The pick fills `foreground` 10%
 * and keeps it while pressed; no tick (menus.md). Multi-select rows end in a tick box, as a
 * checkbox item does.
 */
@Composable
private fun OptionRow(option: QuestionOption, selected: Boolean, multi: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        when {
            selected -> colors.foreground.copy(alpha = 0.10f)
            pressed -> colors.foreground.copy(alpha = 0.06f)
            else -> Color.Transparent
        },
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "question-option",
    )
    val (label, recommended) = splitRecommended(option.label)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .background(fill, OptionShape)
            .clickable(interactionSource = interaction, indication = null, role = if (multi) Role.Checkbox else Role.RadioButton, onClick = onClick)
            .semantics { this.selected = selected }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(label, style = type.row.copy(fontSize = 15.sp, lineHeight = 21.sp), color = colors.foreground, modifier = Modifier.weight(1f, fill = false))
                if (recommended) {
                    Text("Recommended", style = type.caption.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground)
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
            .size(18.dp)
            .background(if (selected) colors.foreground else Color.Transparent, shape)
            .border(1.5.dp, if (selected) colors.foreground else colors.foreground.copy(alpha = 0.2f), shape),
        contentAlignment = Alignment.Center,
    ) {
        if (selected) Icon(TroupeIcons.Check, contentDescription = null, tint = colors.background, modifier = Modifier.size(12.dp))
    }
}

/**
 * "Answer in my own words": a row with a pencil that focuses the composer, whose Send answers.
 * Once the composer carries an answer the row shows it, picked.
 */
@Composable
private fun OwnWordsRow(typed: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val answered = typed.isNotBlank()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .background(if (answered) colors.foreground.copy(alpha = 0.10f) else Color.Transparent, OptionShape)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Edit, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        Text(
            if (answered) typed else "Answer in my own words",
            style = type.row.copy(fontSize = 15.sp, lineHeight = 21.sp),
            color = if (answered) colors.foreground else colors.secondaryForeground,
            maxLines = 2,
        )
    }
}
