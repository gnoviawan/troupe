package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.connectors.InstallOutcome
import dev.usetroupe.android.core.data.connectors.facts
import dev.usetroupe.android.core.data.connectors.target
import dev.usetroupe.android.core.data.connectors.warningWords
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.CardTitle
import dev.usetroupe.android.core.design.ScrollBox
import dev.usetroupe.android.core.design.SwitchTrack
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.keyCovered
import dev.usetroupe.android.core.design.sheet.CoveredFact
import dev.usetroupe.android.core.design.sheet.ReviewFact
import dev.usetroupe.android.core.design.sheet.ReviewWarning
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.visible
import dev.usetroupe.android.core.model.InstallField

/** The computer refuses an answer sooner than this after it sent the card, as with a browser ticket. */
private const val INSTALL_GUARD_MS = BROWSER_TICKET_GUARD_MS

/**
 * An agent asks to install a connector: which one, where it points, and who gets it. Review opens all of it in
 * [InstallSheet], the only place with Install.
 */
@Composable
internal fun InstallPrompt(ask: InstallAsk, onEvent: (ComposerEvent) -> Unit, typing: Boolean = false) {
    val gate = rememberAnswerGate(ask.requestId, INSTALL_GUARD_MS)
    DecisionCard(
        tag = "install-card",
        buttons = {
            ButtonRow {
                DecisionButton("Review", primary = !typing, enabled = ask.step != InstallStep.Declining) {
                    gate.open { onEvent(ComposerEvent.ShowInstall(ask.requestId)) }
                }
                DecisionButton("Decline", enabled = ask.step == null) { gate.answer { onEvent(ComposerEvent.Install(InstallEvent.Decline)) } }
            }
        },
    ) {
        val type = TroupeTheme.typography
        ScrollBox(maxHeight = Dp.Unspecified) {
            Column(Modifier.padding(DecisionSides).padding(bottom = 9.dp)) {
                DecisionTitle("Add the ${ask.card.title} connector?")
                DecisionNote("${ask.agentName} wants to use it.")
            }
            Row(Modifier.fillMaxWidth().padding(DecisionSides), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    visible(ask.card.review?.view?.run { url?.let(::keyCovered) ?: target() }.orEmpty().removePrefix("https://")),
                    style = type.command,
                    color = TroupeTheme.colors.foreground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Clip,
                    modifier = Modifier.weight(1f).fadeEnd(),
                )
                Text("${ask.computer}, every chat", style = type.listSecond, color = TroupeTheme.colors.mutedForeground)
            }
            ask.problem?.let { DecisionNote(it, Modifier.padding(DecisionSides).padding(top = 6.dp)) }
        }
    }
}

/**
 * All of an install: what to know about it, the fields to fill in, then what runs or where it connects and who can
 * use it. Install is there once the computer made a review of the fields as they are; until then it is Review.
 */
@Composable
internal fun InstallSheet(ask: InstallAsk, onEvent: (ComposerEvent) -> Unit) {
    val review = ask.review
    // A changed review is a new thing to agree to, so a tap meant for the one before it does nothing.
    val gate = rememberAnswerGate(ask.card, INSTALL_GUARD_MS)
    val send: (InstallEvent) -> Unit = { event -> gate.answer { onEvent(ComposerEvent.Install(event)) } }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = visible("Add ${ask.card.title}?"),
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        footer = {
            ButtonRow {
                if (review != null) {
                    val label = if (ask.step == InstallStep.Installing) "Installing…" else "Install"
                    DecisionButton(label, primary = true, enabled = ask.step == null) { send(InstallEvent.Install) }
                } else {
                    val label = if (ask.step == InstallStep.Reviewing) "Checking…" else "Review"
                    DecisionButton(label, primary = true, enabled = ask.step == null) { send(InstallEvent.Review) }
                }
                DecisionButton("Decline", enabled = ask.step == null) { send(InstallEvent.Decline) }
            }
        },
    ) {
        ask.problem?.let { ReviewWarning(visible(it), Modifier.testTag("install-problem").semantics { liveRegion = LiveRegionMode.Polite }) }
        // Over everything that can push them out of sight, and there while a field is typed in, so nothing jumps.
        ask.card.review?.view?.warningWords(ask.computer).orEmpty().forEach { ReviewWarning(visible(it.text), danger = it.danger) }
        ask.card.fields.forEach { InstallFieldBlock(ask, it) { text -> onEvent(ComposerEvent.Install(InstallEvent.Type(it.id, text))) } }
        if (review == null) {
            ReviewFact("Who can use it", "Every agent on ${ask.computer}, from the next chat on")
            DecisionNote("Fill this in, then review what ${ask.computer} will run.", Modifier.padding(start = 24.dp, top = 4.dp, end = 20.dp, bottom = 12.dp))
        } else {
            review.facts(ask.computer).forEach { CoveredFact(it.label, it.value, code = it.code) }
        }
    }
}

@Composable
private fun InstallFieldBlock(ask: InstallAsk, field: InstallField, onText: (String) -> Unit) {
    val value = ask.values[field.id]
    val sides = Modifier.fillMaxWidth().padding(start = 24.dp, end = 20.dp)
    if (field.format == "boolean") {
        val on = value == "true"
        Row(
            sides
                .heightIn(min = 48.dp)
                .toggleable(value = on, interactionSource = null, indication = null, role = Role.Switch) { onText(it.toString()) },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FieldWords(field, Modifier.weight(1f))
            SwitchTrack(on, enabled = true, remember { MutableInteractionSource() })
        }
        return
    }
    Column(sides.padding(top = 6.dp, bottom = 4.dp)) {
        FieldWords(field, Modifier.padding(bottom = 5.dp))
        val choices = field.choices
        if (choices != null) {
            choices.forEach { OptionRow(QuestionOption(it, it), selected = it == value, multi = false) { onText(it) } }
        } else {
            DecisionField(
                text = value,
                description = installFieldDescription(field),
                error = if (field.id in ask.missing) "Fill this in to go on" else null,
                keyboard = if (field.format == "number") KeyboardType.Decimal else KeyboardType.Text,
                secret = field.isSecret,
                hint = field.placeholder?.let(::visible),
                onText = onText,
            )
        }
        if (field.isSecret) {
            Text(
                "Saved on ${ask.computer}. It does not go into the chat.",
                style = TroupeTheme.typography.meta,
                color = TroupeTheme.colors.mutedForeground,
                modifier = Modifier.padding(top = 4.dp),
            )
        }
    }
}

@Composable
private fun FieldWords(field: InstallField, modifier: Modifier) {
    val type = TroupeTheme.typography
    Column(modifier) {
        Text(visible(if (field.isRequired) field.label else "${field.label} (optional)"), style = type.listSecond, color = TroupeTheme.colors.secondaryForeground)
        field.description?.let { Text(visible(it), style = type.listSecond, color = TroupeTheme.colors.mutedForeground) }
    }
}

/** How an install ended, until the reader puts it away or sends the next message. */
@Composable
internal fun InstallOutcomeCard(outcome: InstallOutcome, onDone: () -> Unit) {
    DecisionCard(
        tag = "install-outcome",
        buttons = { ButtonRow { DecisionButton("Done", onClick = onDone) } },
    ) {
        ScrollBox(maxHeight = Dp.Unspecified) {
            Column(Modifier.padding(DecisionSides)) {
                CardTitle(visible(outcome.title))
                outcome.lines.forEachIndexed { i, line -> DecisionNote(line, Modifier.padding(top = if (i == 0) 9.dp else 4.dp)) }
            }
        }
    }
}
