package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.domain.ModeReach
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.ScrollBox
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.visible
import dev.usetroupe.android.feature.chat.transcript.cards.CardMarkdown
import dev.usetroupe.android.feature.chat.work.plural

private const val QUESTION = "Start with this plan?"
private const val WHOLE = "Read the whole plan"
private const val START = "Start"
private const val ASK_FIRST = "Ask first"
private const val NOT_YET = "Not yet"

/** The steps on the card. All of the plan is in the sheet. */
private const val STEPS = 4

/**
 * A plan the agent asks to start with (mockup `d-plan`): its first steps, the way to all of it and the answers. The
 * words typed under it say what to change.
 */
@Composable
internal fun PlanPrompt(request: PermissionRequest, plan: String, onEvent: (ComposerEvent) -> Unit, typing: Boolean) {
    val steps = remember(plan) { planSteps(plan) }
    val whole = { onEvent(ComposerEvent.ShowCommand(request.requestId)) }
    val type = TroupeTheme.typography
    val row = with(LocalDensity.current) { lineOf(type.listTitle).toDp() } + 8.dp
    val first = steps.firstOrNull() ?: remember(plan) { plan.lineSequence().map { it.trim('#', ' ', '*') }.firstOrNull { it.isNotEmpty() }.orEmpty().take(120) }
    DecisionCard(
        tag = "plan-card",
        bodyMax = row * STEPS,
        folded = typing,
        // The steps are not the plan: each is cut to a row, and what the agent wrote around them is not here.
        cut = true,
        title = {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DecisionTitle(QUESTION, Modifier.weight(1f))
                if (steps.isNotEmpty()) Text(plural(steps.size, "step"), style = type.listSecond, color = TroupeTheme.colors.mutedForeground, maxLines = 1)
            }
        },
        note = { askingLine(request, null)?.let { DecisionNote(it) } },
        more = { ShowAllRow(WHOLE, whole) },
        brief = { PlanBrief(first, question = null, whole) },
        least = { PlanBrief(first, QUESTION, whole) },
        buttons = { PlanButtons(request, onEvent, typing) },
    ) {
        ScrollBox(Modifier.fillMaxWidth().padding(DecisionSides).testTag("plan-steps"), maxHeight = Dp.Unspecified) {
            if (steps.isEmpty()) CardMarkdown(plan) else steps.take(STEPS).forEachIndexed { i, step -> PlanStepRow(i + 1, step) }
        }
    }
}

@Composable
private fun PlanStepRow(number: Int, step: String) {
    val style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Normal)
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp).semantics(mergeDescendants = true) {}) {
        Text("$number", style = style, color = TroupeTheme.colors.mutedForeground, modifier = Modifier.widthIn(min = 24.dp).padding(end = 4.dp))
        Text(
            visible(step),
            style = style,
            color = TroupeTheme.colors.foreground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Clip,
            modifier = Modifier.weight(1f).fadeEnd(),
        )
    }
}

/** The plan in one row, all of it on a tap. With [question] the row also says what the buttons under it answer. */
@Composable
private fun PlanBrief(first: String, question: String?, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .testTag(if (question == null) "plan-brief" else "plan-least")
            .clearAndSetSemantics { contentDescription = listOfNotNull(question, "$WHOLE: $first").joinToString(" ") },
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            if (question != null) Text(question, style = type.listSecond, color = colors.secondaryForeground, maxLines = 1)
            Text(
                visible(first),
                style = type.listTitle.copy(fontWeight = FontWeight.Normal),
                color = colors.foreground,
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Clip,
                modifier = Modifier.fillMaxWidth().fadeEnd(),
            )
        }
        Icon(TroupeIcons.Maximize2, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
    }
}

/** Start, Ask first and Not yet. An answer that lets the agent go on without asking is confirmed in the agent's own words. */
@Composable
private fun PlanButtons(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit, typing: Boolean = false) {
    val answers = remember(request.options, request.agentId) { planAnswers(request.options, request.agentId) }
    val gate = rememberAnswerGate(request.requestId)
    val sent = request.sent
    fun answer(optionId: String?) = gate.answer { onEvent(ComposerEvent.RespondPermission(request.requestId, optionId)) }
    fun pick(option: PermissionChoice) {
        if (!option.needsConfirm()) return answer(option.optionId)
        gate.open { onEvent(ComposerEvent.AskAlways(request.requestId, option.optionId, option.name, request.toolTitle)) }
    }
    fun label(optionId: String?, name: String) = if (sent != null && sent.optionId == optionId) SENDING else name
    Column {
        ButtonRow(Modifier.semantics { contentDescription = "Answers to the plan" }) {
            answers.start?.let { DecisionButton(label(it.optionId, START), primary = !typing, enabled = sent == null) { pick(it) } }
            answers.askFirst?.let { DecisionButton(label(it.optionId, ASK_FIRST), enabled = sent == null) { pick(it) } }
            DecisionButton(label(answers.notYet.optionId, NOT_YET), enabled = sent == null) { answer(answers.notYet.optionId) }
        }
        QuietOptions(answers.others, ::label, enabled = sent == null, onPick = ::pick, modifier = Modifier.weight(1f, fill = false))
    }
}

/** The whole plan as its agent wrote it, over the same answers. */
@Composable
internal fun PlanSheet(request: PermissionRequest, plan: String, onEvent: (ComposerEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = "Plan",
        bodyPadding = PaddingValues(horizontal = 24.dp),
        footer = { PlanButtons(request, onEvent) },
    ) {
        Box(Modifier.testTag("plan-whole").padding(bottom = 12.dp)) { CardMarkdown(plan) }
    }
}

/**
 * Start asks once more when it also lets the agent change files without a question: here it says so, with the agent's
 * name for it. An answer after which the agent never asks has the words and the colour of a risk.
 */
@Composable
internal fun StartPlanSheet(request: PermissionRequest, confirm: ComposerSheet.ConfirmAlways, computer: String?, onEvent: (ComposerEvent) -> Unit) {
    val gate = rememberAnswerGate(confirm.requestId)
    val neverAsks = request.options.any { it.optionId == confirm.optionId && it.reach(request.agentId) == ModeReach.NeverAsks }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = "Start without asking first?",
        bodyPadding = PaddingValues(horizontal = 24.dp),
        bodySpacing = 12.dp,
        footer = {
            ButtonRow {
                TroupeButton(
                    START,
                    onClick = { gate.answer { onEvent(ComposerEvent.RespondPermission(confirm.requestId, confirm.optionId)) } },
                    variant = if (neverAsks) TroupeButtonVariant.Destructive else TroupeButtonVariant.Primary,
                    size = TroupeButtonSize.Phone,
                )
                DecisionButton("Cancel") { onEvent(ComposerEvent.CloseSheet) }
            }
        },
    ) {
        DecisionNote(if (neverAsks) neverAsksWords(request.agentName, computer) else "${request.agentName} starts with the plan and does not ask before each change. It calls this:")
        Text(
            visible(confirm.label),
            style = TroupeTheme.typography.listTitle,
            color = TroupeTheme.colors.foreground,
            modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp).background(TroupeTheme.colors.muted, WellShape).padding(horizontal = 14.dp, vertical = 12.dp),
        )
    }
}
