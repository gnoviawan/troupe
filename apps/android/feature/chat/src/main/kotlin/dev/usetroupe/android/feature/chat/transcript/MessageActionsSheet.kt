package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.transcript.markdown.markdownPlainText
import kotlinx.coroutines.delay

/** After Copy the tick shows, then the sheet closes (`SHEET_COPY_TICK_MS`, `MessageActions.tsx:248`). */
internal const val SHEET_COPY_TICK_MS = 400L

/** What Retry's subtitle says: it sends the chat's last prompt again (`ChatViewModel.retryLastTurn`). */
internal const val RETRY_SUBTITLE = "Sends your last message again"

/** One row of the actions sheet. */
internal enum class SheetAction { Copy, SelectText, CopyMarkdown, Share, SaveToNotes, Edit, Retry }

/** Edit and Retry change the chat, so they sit apart under a divider. */
internal val SheetAction.changesChat: Boolean get() = this == SheetAction.Edit || this == SheetAction.Retry

/**
 * The rows for [row], in order (mockup `c-message-actions`): the safe ones first, then the ones
 * that change the chat. Copy as Markdown shows only on a reply whose source differs from its
 * plain text; a user prompt is plain text already. Edit and Retry follow [editEnabled] and
 * [TranscriptRow.Assistant.retryOffered], which the mapping turns off on a view-only link and while
 * a turn runs.
 */
internal fun sheetActions(row: TranscriptRow, notesEnabled: Boolean, editEnabled: Boolean = true): List<SheetAction> = buildList {
    add(SheetAction.Copy)
    add(SheetAction.SelectText)
    if (row is TranscriptRow.Assistant && markdownPlainText(row.turnText) != row.turnText.trim()) add(SheetAction.CopyMarkdown)
    add(SheetAction.Share)
    when (row) {
        is TranscriptRow.User -> {
            if (notesEnabled && row.text.isNotBlank()) add(SheetAction.SaveToNotes)
            if (editEnabled && row.text.isNotBlank()) add(SheetAction.Edit)
        }
        is TranscriptRow.Assistant -> {
            if (notesEnabled && row.markdown.isNotBlank()) add(SheetAction.SaveToNotes)
            if (row.retryOffered) add(SheetAction.Retry)
        }
        else -> Unit
    }
}

/**
 * The long-press sheet: a two-line quote of the message (the agent's logo before a reply's), then
 * the actions. Copy swaps its icon for a check, then the sheet closes. It draws in the chat's
 * [TranscriptOverlayBox] so its scrim covers the app header. System back closes it.
 */
@Composable
internal fun MessageActionsSheet(
    row: TranscriptRow?,
    notesEnabled: Boolean,
    editEnabled: Boolean,
    agent: TranscriptAgent?,
    onDismiss: () -> Unit,
    onSelectText: (TranscriptRow) -> Unit,
    onEvent: (TranscriptEvent) -> Unit,
) {
    // Keep the last row while the sheet animates out.
    val last = remember { LastRow() }
    if (row != null) last.row = row
    val target = last.row
    var copied by remember(target) { mutableStateOf<SheetAction?>(null) }
    // The sheet rises from the bottom: a keyboard left up by the composer would cover it.
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    LaunchedEffect(row != null) {
        if (row != null) {
            focus.clearFocus()
            keyboard?.hide()
        }
    }
    LaunchedEffect(copied) {
        if (copied != null) {
            delay(SHEET_COPY_TICK_MS)
            onDismiss()
        }
    }
    AboveHeader {
        TroupeMobileSheet(
            visible = row != null,
            onDismissRequest = onDismiss,
            title = if (target is TranscriptRow.User) "Message" else "Reply",
            bodyPadding = PaddingValues(bottom = 8.dp),
            bodySpacing = 0.dp,
        ) {
            if (target == null) return@TroupeMobileSheet
            MessageQuote(target, agent)
            val actions = sheetActions(target, notesEnabled, editEnabled)
            actions.forEachIndexed { index, action ->
                if (action.changesChat && actions.getOrNull(index - 1)?.changesChat != true) SheetDivider()
                when (action) {
                    SheetAction.Copy, SheetAction.CopyMarkdown -> ActionItem(
                        title = if (action == SheetAction.Copy) "Copy" else "Copy as Markdown",
                        icon = if (action == SheetAction.Copy) TroupeIcons.Copy else TroupeIcons.FileCode,
                        done = copied == action,
                        onClick = {
                            if (copied == null) {
                                val text = if (action == SheetAction.Copy) plainTextOf(target) else copyTextOf(target)
                                onEvent(TranscriptEvent.Copy(text))
                                copied = action
                            }
                        },
                    )
                    SheetAction.SelectText -> ActionItem("Select text", TroupeIcons.TextSelect) {
                        onDismiss()
                        onSelectText(target)
                    }
                    SheetAction.Share -> ActionItem("Share", TroupeIcons.Share) {
                        onDismiss()
                        onEvent(TranscriptEvent.Share(plainTextOf(target)))
                    }
                    SheetAction.SaveToNotes -> ActionItem("Save to Notes", TroupeIcons.Note) {
                        onDismiss()
                        messageIdOf(target)?.let { onEvent(TranscriptEvent.SaveToNotes(it, copyTextOf(target))) }
                    }
                    SheetAction.Edit -> ActionItem("Edit", TroupeIcons.Edit) {
                        onDismiss()
                        if (target is TranscriptRow.User) onEvent(TranscriptEvent.Edit(target.messageId, target.editText))
                    }
                    SheetAction.Retry -> ActionItem("Retry", TroupeIcons.RotateCcw, subtitle = RETRY_SUBTITLE) {
                        onDismiss()
                        messageIdOf(target)?.let { onEvent(TranscriptEvent.Retry(it)) }
                    }
                }
            }
        }
    }
}

/** `c-quote`: 16dp in from the sheet's sides, `muted` fill, 12dp radius, 12x10, two lines then an ellipsis. */
@Composable
private fun MessageQuote(row: TranscriptRow, agent: TranscriptAgent?) {
    val colors = TroupeTheme.colors
    val text = remember(row) { quoteTextOf(row) }
    val logo = agent?.logo?.takeIf { row is TranscriptRow.Assistant }
    val annotated = buildAnnotatedString {
        if (logo != null) {
            appendInlineContent(QUOTE_LOGO)
            append(" ")
        }
        append(text)
    }
    val inline = if (logo == null) {
        emptyMap()
    } else {
        mapOf(
            QUOTE_LOGO to InlineTextContent(Placeholder(16.sp, 16.sp, PlaceholderVerticalAlign.TextCenter)) {
                AgentLogo(logo, size = 16.dp, placeholder = {})
            },
        )
    }
    Text(
        annotated,
        inlineContent = inline,
        style = TroupeTheme.typography.row.copy(lineHeight = 20.sp),
        color = colors.secondaryForeground,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier
            .padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            .fillMaxWidth()
            .clip(QuoteShape)
            .background(colors.muted)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    )
}

private const val QUOTE_LOGO = "agent-logo"
private val QuoteShape = RoundedCornerShape(12.dp)

/**
 * `c-mrow`: 52dp (more with a subtitle), 22dp sides, a 20dp `secondary-foreground` glyph 14dp
 * before the 15/20 title, the subtitle 15/18 muted under it. Pressed fills `foreground` at 10%.
 */
@Composable
private fun ActionItem(
    title: String,
    icon: ImageVector,
    subtitle: String? = null,
    done: Boolean = false,
    onClick: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = if (subtitle != null) 60.dp else 52.dp)
            .background(if (pressed) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics { if (done) stateDescription = "Copied" }
            .padding(horizontal = 22.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
            Icon(
                if (done) TroupeIcons.Check else icon,
                contentDescription = null,
                tint = if (done) colors.success else colors.secondaryForeground,
                modifier = Modifier.size(20.dp),
            )
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetRowTitle, color = colors.foreground, maxLines = 1)
            if (subtitle != null) {
                Text(subtitle, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground, maxLines = 2)
            }
        }
    }
}

/** `c-div`: a 0.5dp `border` line, 20dp in from each side, 6dp above and below. */
@Composable
private fun SheetDivider() {
    Box(
        Modifier
            .padding(horizontal = 20.dp, vertical = 6.dp)
            .fillMaxWidth()
            .height(TroupeHairline.Thin)
            .background(TroupeTheme.colors.border),
    )
}

/** The message's source: a user prompt's text, or a reply's markdown (the whole turn on its tail). */
internal fun copyTextOf(row: TranscriptRow): String = when (row) {
    is TranscriptRow.User -> row.copyText
    is TranscriptRow.Assistant -> row.turnText
    else -> ""
}

/** What Copy and Share hand over: the text without markdown syntax. */
internal fun plainTextOf(row: TranscriptRow): String = when (row) {
    is TranscriptRow.Assistant -> markdownPlainText(row.turnText)
    else -> copyTextOf(row)
}

/** The quote at the top of the sheet: the plain text on one run of spaces. */
internal fun quoteTextOf(row: TranscriptRow): String = plainTextOf(row).replace(WHITESPACE, " ").trim()

private val WHITESPACE = Regex("\\s+")

internal fun messageIdOf(row: TranscriptRow): String? = when (row) {
    is TranscriptRow.User -> row.messageId
    is TranscriptRow.Assistant -> row.messageId
    else -> null
}

/** The row the sheet last showed; plain memory so the exit animation keeps its content. */
private class LastRow {
    var row: TranscriptRow? = null
}
