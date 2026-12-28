package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.CardTitle
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.ScrollBox
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * A turn that failed, or that a usage limit stopped, over the input: what happened, then the way on. While the reader
 * writes, the blue is Send's.
 */
@Composable
internal fun FailureTray(failure: ComposerNotice.TurnError, agentName: String, onEvent: (ComposerEvent) -> Unit, typing: Boolean) {
    val colors = TroupeTheme.colors
    val limit = failure.limitReached
    DecisionCard(
        tag = if (limit) "limit-card" else "turn-error-card",
        title = {
            CardTitle(
                if (limit) "$agentName limit reached" else failure.title,
                mark = if (limit) RowMark.Dot(colors.warning, "Limit reached") else RowMark.Dot(colors.destructive, "Failed"),
            )
        },
        buttons = {
            ButtonRow {
                if (failure.canRetry) DecisionButton(failure.retryLabel, primary = !typing) { onEvent(ComposerEvent.RetryTurn) }
                when {
                    limit -> DecisionButton("New chat") { onEvent(ComposerEvent.NewChat) }
                    failure.hasDetails -> DecisionButton("Details") { onEvent(ComposerEvent.ToggleErrorDetails) }
                }
                DismissButton(onEvent)
            }
        },
    ) {
        ScrollBox(Modifier.fillMaxWidth().padding(DecisionSides), maxHeight = Dp.Unspecified) { Reason(failure.message) }
    }
}

@Composable
private fun Reason(text: String, modifier: Modifier = Modifier) =
    Text(text, style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Normal), color = TroupeTheme.colors.secondaryForeground, modifier = modifier)

@Composable
private fun DismissButton(onEvent: (ComposerEvent) -> Unit) =
    DecisionButton("Dismiss", Modifier.semantics { contentDescription = "Dismiss error" }) { onEvent(ComposerEvent.DismissError) }

/** What Copy puts on the clipboard: the error code, then its data. */
internal fun errorDetailsText(failure: ComposerNotice.TurnError): String =
    listOfNotNull(failure.code?.let { "Code $it" }, failure.data).joinToString("\n")

/** All of what the agent or its computer said about a failure. */
@Composable
internal fun FailureSheet(failure: ComposerNotice.TurnError, onEvent: (ComposerEvent) -> Unit) {
    val clipboard = LocalClipboardManager.current
    val details = errorDetailsText(failure)
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.ToggleErrorDetails) },
        title = "What happened",
        bodyPadding = PaddingValues(horizontal = 24.dp),
        bodySpacing = 12.dp,
        footer = {
            ButtonRow {
                if (failure.canRetry) DecisionButton(failure.retryLabel, primary = true) { onEvent(ComposerEvent.RetryTurn) }
                if (details.isNotEmpty()) DecisionButton("Copy") { clipboard.setText(AnnotatedString(details)) }
                DismissButton(onEvent)
            }
        },
    ) {
        Reason(failure.message)
        if (details.isNotEmpty()) {
            Text(details, style = TroupeTheme.typography.command, color = TroupeTheme.colors.mutedForeground, modifier = Modifier.padding(bottom = 12.dp))
        }
    }
}
