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
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.ScrollBox
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.ownWidth
import dev.usetroupe.android.core.design.visible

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

/** All that was typed into this question, step by step. */
fun AgentQuestion.ownWords(): ComposerDraft = ComposerDraft(steps.map { it.otherText }.filter { it.isNotBlank() }.joinToString("\n\n"))

/** What [answerInOwnWords] leaves: the question with the typed answer, and whether to submit it. */
data class OwnWordsAnswer(val question: AgentQuestion, val submit: Boolean)

/** The status at the end of the stepper: `{n} selected` on a multi step, `{n} skipped` on the last step. */
fun questionStatus(question: AgentQuestion): String? {
    val step = question.steps.getOrNull(question.index) ?: return null
    if (step.multiSelect && step.selected.isNotEmpty()) return "${step.selected.size} selected"
    val skipped = question.steps.count { it.skipped }
    if (question.index == question.steps.lastIndex && skipped > 0) return "$skipped skipped"
    return null
}

/**
 * A question of the agent: its words, the choices and "Answer in my own words", which hands over to the
 * composer ([onOwnWords]); its Send answers. Several questions have a stepper. [typing] leaves the blue to Send.
 */
@Composable
internal fun QuestionPanel(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit, onOwnWords: () -> Unit = {}, typing: Boolean = false) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val step = question.steps.getOrNull(question.index) ?: return
    val gate = rememberAnswerGate(question.requestId to question.index)
    DecisionCard(
        tag = "question-card",
        title = {
            val stepper = questionStepLabel(question)
            val status = questionStatus(question)
            if (stepper != null || status != null) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    stepper?.let { Stepper(question.steps.size, question.index, it) }
                    Spacer(Modifier.weight(1f))
                    status?.let { Text(it, style = type.meta, color = colors.mutedForeground) }
                }
            }
        },
        buttons = {
            val last = question.index >= question.steps.lastIndex
            ButtonRow {
                DecisionButton(
                    questionPrimaryLabel(question),
                    primary = !typing,
                    enabled = if (last) question.canAnswer() else step.answered && !question.submitting,
                ) { gate.answer { onEvent(if (last) QuestionEvent.Submit else QuestionEvent.Next) } }
                DecisionButton("Skip", Modifier.ownWidth(), enabled = !question.submitting) { gate.answer { onEvent(question.skipEvent()) } }
            }
        },
    ) {
        // Each step opens at its own top; the buttons stay the same ones.
        ScrollBox(maxHeight = Dp.Unspecified, state = key(question.index) { rememberScrollState() }) {
            Column(Modifier.padding(DecisionSides)) {
                step.eyebrow?.takeIf { it != step.heading }?.let { DecisionNote(it) }
                DecisionTitle(step.heading)
                step.note?.let { DecisionNote(it) }
                if (step.multiSelect) DecisionNote("Select all that apply.")
                if (step.options.isEmpty() && !step.allowFreeText) DecisionNote("The agent gave no options.")
            }
            Column(Modifier.padding(start = TroupeLayout.RaisedInset - OptionInset, top = 9.dp, end = 12.dp)) {
                step.options.forEach { option ->
                    OptionRow(option, selected = option.value in step.selected, multi = step.multiSelect) { onEvent(QuestionEvent.Pick(option.value)) }
                }
                if (step.allowFreeText) OwnWordsRow(typed = step.otherText, onClick = onOwnWords)
            }
        }
    }
}

/** One 18x3 dash per step (the current one `foreground`, the rest `border`), then "1 of 2". */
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
        Text(label, style = TroupeTheme.typography.meta, color = colors.mutedForeground, modifier = Modifier.padding(start = 2.dp))
    }
}

private val OptionShape = RoundedCornerShape(13.dp)

/** From the edge of an option's fill to its words, so these start under the title. */
private val OptionInset = 12.dp

/**
 * A choice: at least 50dp. The pick fills with `foreground` at 10% and keeps it while pressed, without a tick.
 * A row of several picks ends in a tick box.
 */
@Composable
internal fun OptionRow(option: QuestionOption, selected: Boolean, multi: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        colors.foreground.copy(alpha = if (selected) 0.10f else if (pressed) 0.06f else 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "question-option",
    )
    val (label, recommended) = splitRecommended(option.label)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 50.dp)
            .background(fill, OptionShape)
            .clickable(interactionSource = interaction, indication = null, role = if (multi) Role.Checkbox else Role.RadioButton, onClick = onClick)
            .semantics { this.selected = selected }
            .padding(horizontal = OptionInset, vertical = 7.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(visible(label), style = type.sheetRowTitle, color = colors.foreground, modifier = Modifier.weight(1f, fill = false))
                if (recommended) Text("Recommended", style = type.meta, color = colors.mutedForeground)
            }
            option.description?.let { Text(visible(it), style = type.listSecond, color = colors.mutedForeground) }
        }
        if (multi) TickMark(selected)
    }
}

/** The tick box of a row that is the button itself. */
@Composable
private fun TickMark(selected: Boolean) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(6.dp)
    Box(
        Modifier.size(20.dp).then(if (selected) Modifier.background(colors.foreground, shape) else Modifier.border(1.5.dp, colors.mutedForeground, shape)),
        contentAlignment = Alignment.Center,
    ) {
        if (selected) Icon(TroupeIcons.Check, contentDescription = null, tint = colors.background, modifier = Modifier.size(14.dp))
    }
}

/** Focuses the composer, whose Send answers. Once it did, the row shows the answer, picked. */
@Composable
private fun OwnWordsRow(typed: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val answered = typed.isNotBlank()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 50.dp)
            .background(colors.foreground.copy(alpha = if (answered) 0.10f else 0f), OptionShape)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .padding(horizontal = OptionInset, vertical = 7.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            if (answered) typed else "Answer in my own words",
            style = TroupeTheme.typography.sheetRowTitle,
            color = if (answered) colors.foreground else colors.secondaryForeground,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Icon(TroupeIcons.Edit, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
    }
}
