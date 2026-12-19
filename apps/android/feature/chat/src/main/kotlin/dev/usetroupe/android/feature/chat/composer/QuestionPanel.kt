package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.troupeShadow

/** A label ending in `(Recommended)` loses the suffix and gains the badge (`question-panel.tsx:43-49`). */
fun splitRecommended(label: String): Pair<String, Boolean> {
    val match = Regex("""\s*\(recommended\)\s*$""", RegexOption.IGNORE_CASE).find(label) ?: return label to false
    return label.substring(0, match.range.first) to true
}

/** The footer's primary label (`QuestionStepper.tsx:74-80`). */
fun questionPrimaryLabel(question: AgentQuestion): String {
    if (question.index < question.steps.lastIndex) return "Next"
    if (question.steps.size < 2) return "Submit"
    val n = question.steps.count { it.answered }
    return if (n == 1) "Submit 1 answer" else "Submit $n answers"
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
 * The agent question that replaces the composer (`AskUserQuestion.tsx`, `QuestionStepper.tsx`):
 * a radius-16 `card` with a `border`/60 edge and `shadow-prompt-panel`; header, a body that scrolls
 * on its own, footer. `Minus` folds it to a 56dp bar.
 */
@Composable
internal fun QuestionPanel(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.promptPanel, TroupeRadii.XxlShape, fill = colors.card)
            .border(1.dp, colors.border.copy(alpha = 0.6f), TroupeRadii.XxlShape)
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        if (question.minimized) MinimizedQuestion(question, onEvent) else ExpandedQuestion(question, onEvent)
    }
}

@Composable
private fun QuestionTitle(count: Int) {
    val colors = TroupeTheme.colors
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(TroupeIcons.MessageQuestion, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        Text(
            if (count > 1) "Agent questions" else "Agent question",
            style = TroupeTheme.typography.row,
            fontWeight = FontWeight.Medium,
            color = colors.mutedForeground,
            modifier = Modifier.semantics { heading() },
        )
    }
}

/** Step bars: 3dp tall, the current one 22dp in `primary`, others 14dp by state. */
@Composable
private fun QuestionProgress(question: AgentQuestion) {
    val colors = TroupeTheme.colors
    Row(horizontalArrangement = Arrangement.spacedBy(3.dp), verticalAlignment = Alignment.CenterVertically) {
        question.steps.forEachIndexed { i, step ->
            val fill = when {
                i == question.index -> colors.primary
                step.answered -> colors.mutedForeground
                step.skipped -> colors.mutedForeground.copy(alpha = 0.2f)
                else -> colors.border
            }
            Box(Modifier.size(if (i == question.index) 22.dp else 14.dp, 3.dp).background(fill, TroupeRadii.Full))
        }
    }
}

@Composable
private fun ExpandedQuestion(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val step = question.steps.getOrNull(question.index) ?: return
    val multiStep = question.steps.size >= 2
    // Header: border/50 under it, padding 10 / 8 / 8 / 16.
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineBottom(colors.border.copy(alpha = 0.5f), width = 1.dp)
            .padding(start = 16.dp, end = 8.dp, top = 2.dp, bottom = 0.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        QuestionTitle(question.steps.size)
        if (multiStep) QuestionProgress(question)
        Spacer(Modifier.weight(1f))
        if (multiStep) {
            SmallIconAction(
                TroupeIcons.ChevronLeft,
                "Previous question",
                onClick = { onEvent(QuestionEvent.Page(question.index - 1)) },
                box = 44.dp,
                enabled = question.index > 0 && !question.submitting,
            )
            Text(
                "${question.index + 1} / ${question.steps.size}",
                style = TroupeTheme.typography.code,
                color = colors.mutedForeground,
                modifier = Modifier.widthIn(min = 36.dp),
            )
            SmallIconAction(
                TroupeIcons.ChevronRight,
                "Next question",
                onClick = { onEvent(QuestionEvent.Page(question.index + 1)) },
                box = 44.dp,
                enabled = question.index < question.steps.lastIndex && !question.submitting,
            )
        }
        Box(Modifier.padding(horizontal = 4.dp).size(1.dp, 14.dp).background(colors.border))
        SmallIconAction(TroupeIcons.Minus, "Minimize questions", onClick = { onEvent(QuestionEvent.Minimize(true)) }, box = 44.dp)
        SmallIconAction(TroupeIcons.X, "Cancel", onClick = { onEvent(QuestionEvent.Cancel) }, box = 44.dp)
    }
    val screen = LocalConfiguration.current.screenHeightDp.dp
    val maxBody = min(min(screen * 0.55f, 480.dp), maxOf(160.dp, screen - 176.dp))
    Column(Modifier.heightIn(max = maxBody).verticalScroll(rememberScrollState())) {
        Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            step.eyebrow?.takeIf { it != step.heading }?.let {
                Text(it, style = TroupeTheme.typography.row, fontWeight = FontWeight.Medium, color = colors.mutedForeground)
            }
            Text(
                step.heading,
                style = TroupeTheme.typography.field.copy(lineHeight = 22.sp),
                fontWeight = FontWeight.SemiBold,
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
            step.note?.let { Text(it, style = TroupeTheme.typography.row, color = colors.mutedForeground) }
            if (step.multiSelect) Text("Select all that apply.", style = TroupeTheme.typography.row, color = colors.mutedForeground)
        }
        if (step.options.isEmpty() && !step.allowFreeText) {
            Text(
                "The agent provided no options.",
                style = TroupeTheme.typography.row,
                color = colors.mutedForeground,
                modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
            )
        } else {
            Column(Modifier.padding(horizontal = 8.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                step.options.forEachIndexed { i, option ->
                    val dimmed = !step.multiSelect && step.otherText.isNotBlank() && option.value !in step.selected
                    OptionRow(
                        key = i + 1,
                        option = option,
                        selected = option.value in step.selected,
                        multi = step.multiSelect,
                        dimmed = dimmed,
                        onClick = { onEvent(QuestionEvent.Pick(option.value)) },
                    )
                }
                if (step.allowFreeText) {
                    OtherRow(key = step.options.size + 1, text = step.otherText, onText = { onEvent(QuestionEvent.OtherTextChanged(it)) })
                }
            }
        }
    }
    // Footer: border on top, padding 10 / 10 / 10 / 12, the right group 6dp apart.
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border, width = 1.dp)
            .padding(start = 12.dp, end = 10.dp, top = 10.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        questionStatus(question)?.let {
            Text(it, style = TroupeTheme.typography.row, color = colors.mutedForeground.copy(alpha = 0.7f), modifier = Modifier.padding(end = 4.dp))
        }
        val last = question.index == question.steps.lastIndex
        ComposerButton(
            onClick = { onEvent(if (last) QuestionEvent.Submit else QuestionEvent.Next) },
            style = ComposerButtonStyle.Primary,
            height = 44.dp,
            horizontalPadding = 14.dp,
            enabled = step.answered && !question.submitting,
        ) { ButtonLabel(questionPrimaryLabel(question)) }
    }
}

@Composable
private fun RowKey(number: Int, selected: Boolean) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(5.dp)
    Box(
        Modifier
            .height(20.dp)
            .widthIn(min = 20.dp)
            .background(if (selected) colors.primary.copy(alpha = 0.2f) else colors.muted, shape)
            .border(1.dp, if (selected) colors.primary.copy(alpha = 0.25f) else colors.foreground.copy(alpha = 0.08f), shape)
            .padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            "$number",
            style = TroupeTheme.typography.code.copy(fontSize = 13.sp, lineHeight = 18.sp),
            fontWeight = FontWeight.Medium,
            color = if (selected) colors.primary else colors.mutedForeground,
        )
    }
}

/**
 * An option row: 44dp min, radius 8, padding 8 / 12 / 8 / 10, gap 12. Picked rows fill
 * `primary`/7% with a `primary`/30 ring; the right indicator is a circle (single) or a radius-5
 * square (multi), filled with a check when picked.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OptionRow(key: Int, option: QuestionOption, selected: Boolean, multi: Boolean, dimmed: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(
        when {
            selected -> colors.primary.copy(alpha = 0.07f)
            pressed -> colors.foreground.copy(alpha = 0.08f)
            else -> colors.foreground.copy(alpha = 0f)
        },
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "option-row",
    )
    val (label, recommended) = splitRecommended(option.label)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .background(bg, TroupeRadii.LgShape)
            .then(if (selected) Modifier.border(1.dp, colors.primary.copy(alpha = 0.3f), TroupeRadii.LgShape) else Modifier)
            .clickable(interactionSource = interaction, indication = null, role = if (multi) Role.Checkbox else Role.RadioButton, onClick = onClick)
            .semantics { this.selected = selected }
            .padding(start = 10.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        RowKey(key, selected)
        Column(Modifier.weight(1f)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    label,
                    style = TroupeTheme.typography.row.copy(lineHeight = 20.sp),
                    fontWeight = FontWeight.Medium,
                    color = if (dimmed) colors.mutedForeground else colors.foreground,
                )
                if (recommended) RecommendedBadge()
            }
            option.description?.let {
                Text(
                    it,
                    style = TroupeTheme.typography.row.copy(lineHeight = 22.5.sp),
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
        }
        Indicator(selected = selected, multi = multi, modifier = Modifier.padding(top = 2.dp))
    }
}

@Composable
private fun RecommendedBadge() {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .height(18.dp)
            .background(colors.primary.copy(alpha = 0.12f), TroupeRadii.Full)
            .padding(horizontal = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Sparkles, contentDescription = null, tint = colors.primary, modifier = Modifier.size(10.dp))
        Text("Recommended", style = TroupeTheme.typography.caption.copy(fontSize = 12.sp, lineHeight = 16.sp), fontWeight = FontWeight.Medium, color = colors.primary)
    }
}

@Composable
private fun Indicator(selected: Boolean, multi: Boolean, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val shape = if (multi) RoundedCornerShape(5.dp) else CircleShape
    Box(
        modifier
            .size(16.dp)
            .background(if (selected) colors.primaryFill else Color.Transparent, shape)
            .border(1.5.dp, if (selected) colors.primaryFill else colors.foreground.copy(alpha = 0.15f), shape),
        contentAlignment = Alignment.Center,
    ) {
        if (selected) Icon(TroupeIcons.Check, contentDescription = null, tint = colors.primaryForeground, modifier = Modifier.size(10.dp))
    }
}

/** `Your own answer`: the N+1 key, an `Edit` glyph, a 16dp field with the placeholder. */
@Composable
private fun OtherRow(key: Int, text: String, onText: (String) -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    val style = TroupeTheme.typography.field.copy(color = colors.foreground, lineHeight = 20.sp)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .then(if (focused) Modifier.background(colors.background, TroupeRadii.LgShape).border(1.dp, colors.ring.copy(alpha = 0.4f), TroupeRadii.LgShape) else Modifier)
            .padding(start = 10.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RowKey(key, selected = false)
        Icon(
            TroupeIcons.Edit,
            contentDescription = null,
            tint = if (text.isEmpty()) colors.mutedForeground.copy(alpha = 0.7f) else colors.mutedForeground,
            modifier = Modifier.size(13.dp),
        )
        BasicTextField(
            value = text,
            onValueChange = onText,
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            interactionSource = interaction,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            modifier = Modifier.weight(1f).semantics { contentDescription = "Your own answer" },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (text.isEmpty()) {
                        Text("Something else? Type your own answer", style = style.copy(color = colors.mutedForeground.copy(alpha = 0.7f)), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    inner()
                }
            },
        )
    }
}

/** The 56dp bar after `Minus`: title, progress, the question, the step count and `Resume`. */
@Composable
private fun MinimizedQuestion(question: AgentQuestion, onEvent: (QuestionEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val step = question.steps.getOrNull(question.index)
    Row(
        Modifier.fillMaxWidth().height(56.dp).padding(start = 16.dp, end = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        QuestionTitle(question.steps.size)
        if (question.steps.size >= 2) QuestionProgress(question)
        Text(
            step?.heading.orEmpty(),
            style = TroupeTheme.typography.row,
            color = colors.secondaryForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (question.steps.size > 1) {
            Text("${question.index + 1}/${question.steps.size}", style = TroupeTheme.typography.numeric, color = colors.mutedForeground.copy(alpha = 0.7f))
        }
        ComposerButton(
            onClick = { onEvent(QuestionEvent.Minimize(false)) },
            style = ComposerButtonStyle.Secondary,
            height = 44.dp,
            horizontalPadding = 12.dp,
        ) {
            ButtonLabel("Resume")
            Icon(TroupeIcons.ChevronUp, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        }
    }
}
