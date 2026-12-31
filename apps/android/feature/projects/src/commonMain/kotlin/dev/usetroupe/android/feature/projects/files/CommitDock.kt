package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The commit box in the composer's place: one line that grows, and one button. It commits, and it
 * pushes when there is nothing left to write. On top of it, why the last step failed with the button
 * that helps, or [hold], why nothing can be done now. With a [fixed] hold this phone can never commit
 * here, so there is no box.
 */
@Composable
internal fun CommitDock(changes: ChangesUiState, canWrite: Boolean, hold: String?, fixed: Boolean, onEvent: (FilesEvent) -> Unit) {
    val action = changes.action.takeUnless { fixed || changes.phase != LoadPhase.Ready }
    val trouble = changes.trouble.takeIf { hold == null }
    if (action == null && trouble == null && (hold == null || changes.phase != LoadPhase.Ready)) return
    RaisedCard(Modifier.padding(bottom = 8.dp), shape = TroupeRadii.DockShape) {
        val alone = action == null
        when {
            hold != null -> DockLine(hold, failed = false, alone = alone)
            trouble != null -> Trouble(trouble, alone = alone, onEvent = onEvent)
        }
        if (action == null) return@RaisedCard
        val enabled = canWrite && action.enabled && changes.busy == null
        if (changes.rows.isEmpty()) {
            DockButton(action, full = true, enabled = enabled, busy = changes.busy, onEvent = onEvent, modifier = Modifier.fillMaxWidth().padding(8.dp))
        } else {
            Row(verticalAlignment = Alignment.Bottom) {
                MessageField(changes.message, changes.messageId, onChange = { onEvent(FilesEvent.Message(it)) })
                DockButton(action, full = false, enabled = enabled, busy = changes.busy, onEvent = onEvent, modifier = Modifier.padding(end = 8.dp, bottom = 8.dp))
            }
        }
    }
}

@Composable
private fun ColumnScope.Trouble(trouble: GitTrouble, alone: Boolean, onEvent: (FilesEvent) -> Unit) {
    DockLine(trouble.text, failed = true, alone = alone && trouble.help == null)
    trouble.help?.let { help ->
        TroupeButton(
            help.label,
            onClick = { onEvent(FilesEvent.Help(help)) },
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.PhoneSmall,
            modifier = Modifier.padding(start = TroupeLayout.RaisedInset, top = 10.dp, bottom = if (alone) 14.dp else 2.dp),
        )
    }
}

/** The words over the box. Long ones scroll, so the buttons under them stay on the screen. */
@Composable
private fun ColumnScope.DockLine(text: String, failed: Boolean, alone: Boolean) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .weight(1f, fill = false)
            .padding(start = TroupeLayout.RaisedInset, end = TroupeLayout.RaisedInset, top = 14.dp, bottom = if (alone) 14.dp else 0.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (failed) {
            Icon(TroupeIcons.AlertCircle, contentDescription = "Failed", tint = colors.destructive, modifier = Modifier.padding(top = 2.dp).size(16.dp))
        }
        Text(
            text,
            style = TroupeTheme.typography.listSecond,
            color = if (failed) colors.foreground else colors.mutedForeground,
            modifier = Modifier.weight(1f).heightIn(max = 152.dp).verticalScroll(rememberScrollState()),
        )
    }
}

@Composable
private fun RowScope.MessageField(message: String, id: Int, onChange: (String) -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    // The field owns its text while it shows: a slow answer of the page must not take letters back.
    var field by remember(id) { mutableStateOf(TextFieldValue(message, TextRange(message.length))) }
    Box(
        Modifier
            .weight(1f)
            .padding(start = TroupeLayout.RaisedInset, end = 8.dp, top = 14.dp, bottom = 14.dp)
            .heightIn(min = 24.dp, max = 144.dp)
            .verticalScroll(rememberScrollState()),
    ) {
        BasicTextField(
            value = field,
            onValueChange = {
                val changed = it.text != field.text
                field = it
                if (changed) onChange(it.text)
            },
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Default),
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = MESSAGE },
            decorationBox = { inner ->
                Box {
                    if (field.text.isEmpty()) {
                        Text(MESSAGE, style = style, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    inner()
                }
            },
        )
    }
}

private const val MESSAGE = "Commit message"

@Composable
private fun DockButton(
    action: GitAction,
    full: Boolean,
    enabled: Boolean,
    busy: GitBusy?,
    onEvent: (FilesEvent) -> Unit,
    modifier: Modifier,
) {
    val label = when (action) {
        is GitAction.Commit -> "Commit"
        is GitAction.Push -> if (full) action.full else action.label
    }
    val working = busy == GitBusy.Committing || busy == GitBusy.Pushing
    TroupeButton(
        onClick = { onEvent(if (action is GitAction.Commit) FilesEvent.Commit else FilesEvent.Push) },
        modifier = modifier,
        size = if (full) TroupeButtonSize.Phone else TroupeButtonSize.PhoneSmall,
        enabled = enabled,
    ) {
        if (working) TroupeSpinner(size = 14.dp, tint = LocalContentColor.current)
        val words = when (busy) {
            GitBusy.Committing -> "Committing"
            GitBusy.Pushing -> "Pushing"
            else -> label
        }
        Text(words, style = LocalTextStyle.current, color = LocalContentColor.current, textAlign = TextAlign.Center, maxLines = 2)
    }
}
