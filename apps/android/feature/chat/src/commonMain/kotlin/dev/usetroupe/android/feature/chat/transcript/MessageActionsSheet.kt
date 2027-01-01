package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.DarkenBars
import dev.usetroupe.android.core.design.MenuMotion
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.rememberMenuMotion
import dev.usetroupe.android.core.design.sheet.OverPage
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.transcript.markdown.markdownPlainText
import kotlinx.coroutines.delay

/** After Copy the tick shows, then the menu closes (`SHEET_COPY_TICK_MS`, `MessageActions.tsx:248`). */
internal const val SHEET_COPY_TICK_MS = 400L

/**
 * One row of the long-press menu (v2 G1). Fork chat from here is not offered: the host has no
 * route to fork a chat at a message (none in `crates/troupe-protocol/src/ws`, and the PWA has no
 * fork either), so the row stays hidden rather than doing nothing.
 */
internal enum class SheetAction(val label: String) {
    Copy("Copy"),
    CopyMarkdown("Copy as Markdown"),
    Edit("Edit and resend"),
    Retry("Retry from here"),
    SelectText("Select text"),
    Share("Share"),
    SaveToNotes("Save to Notes"),
}

/** Select text and the hand-offs sit under v2's divider; the first group copies or changes the chat. */
internal val SheetAction.belowDivider: Boolean
    get() = this == SheetAction.SelectText || this == SheetAction.Share || this == SheetAction.SaveToNotes

/**
 * The rows for [row], in v2's order: Copy, then Copy as Markdown on a reply whose source differs
 * from its plain text, Edit and resend on an editable prompt, Retry from here where the chat's
 * last prompt can be sent again ([TranscriptRow.User.retryOffered],
 * [TranscriptRow.Assistant.retryOffered]); under the divider Select text (not for words among a
 * turn's steps), Share and, with notes,
 * Save to Notes. The mapping turns Edit and Retry off on a view-only link and while a turn runs.
 */
internal fun sheetActions(row: TranscriptRow, notesEnabled: Boolean, editEnabled: Boolean = true): List<SheetAction> = buildList {
    // A message of attachments alone has no words to copy, select or share.
    val wordless = row is TranscriptRow.User && row.text.isBlank()
    if (!wordless) add(SheetAction.Copy)
    when (row) {
        is TranscriptRow.User -> {
            if (editEnabled && (!wordless || row.attachments.isNotEmpty())) add(SheetAction.Edit)
            if (row.retryOffered) add(SheetAction.Retry)
        }
        is TranscriptRow.Assistant -> {
            if (markdownPlainText(row.turnText) != row.turnText.trim()) add(SheetAction.CopyMarkdown)
            if (row.retryOffered) add(SheetAction.Retry)
        }
        else -> Unit
    }
    if (wordless) return@buildList
    if (row !is TranscriptRow.Assistant || !row.amongSteps) add(SheetAction.SelectText)
    add(SheetAction.Share)
    val text = when (row) {
        is TranscriptRow.User -> row.copyText
        is TranscriptRow.Assistant -> row.markdown
        else -> ""
    }
    if (notesEnabled && text.isNotBlank()) add(SheetAction.SaveToNotes)
}

/** A long-pressed message and where it sits on screen (window coordinates), if known. */
@Immutable
internal data class MenuTarget(val row: TranscriptRow, val bounds: Rect?)

/**
 * The long-press menu (v2 G1): the scrim dims everything but the message, which reads as lifted
 * above it, and a 240dp menu opens next to it, above when there is room, else below, on the
 * message's side. It draws over the whole page, so the scrim covers the header.
 * A tap on the scrim or system back closes it; Copy swaps its icon for a check, then closes.
 */
@Composable
internal fun MessageActionsSheet(
    target: MenuTarget?,
    notesEnabled: Boolean,
    editEnabled: Boolean,
    onDismiss: () -> Unit,
    onSelectText: (TranscriptRow) -> Unit,
    onEvent: (TranscriptEvent) -> Unit,
) {
    // Keep the last target while the menu fades out.
    val last = remember { LastTarget() }
    if (target != null) last.target = target
    val shown = last.target
    val visible = target != null
    var copied by remember(shown) { mutableStateOf<SheetAction?>(null) }
    // The menu covers the composer: a keyboard it left up would cover the menu.
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    LaunchedEffect(visible) {
        if (visible) {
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
    SystemBackHandler(enabled = visible, onBack = onDismiss)
    val motion = rememberMenuMotion(visible)
    if (shown == null || !motion.rendered) return
    DarkenBars(up = visible, navigation = true)
    OverPage {
        MenuLayer(
            target = shown,
            motion = motion,
            onDismiss = onDismiss,
        ) {
            val actions = sheetActions(shown.row, notesEnabled, editEnabled)
            actions.forEachIndexed { index, action ->
                if (action.belowDivider && actions.getOrNull(index - 1)?.belowDivider == false) MenuDivider()
                MenuRow(
                    title = action.label,
                    icon = action.icon,
                    done = copied == action,
                    onClick = {
                        when (action) {
                            SheetAction.Copy, SheetAction.CopyMarkdown -> if (copied == null) {
                                val row = shown.row
                                onEvent(TranscriptEvent.Copy(if (action == SheetAction.Copy) plainTextOf(row) else copyTextOf(row)))
                                copied = action
                            }
                            SheetAction.Edit -> {
                                onDismiss()
                                (shown.row as? TranscriptRow.User)?.let { onEvent(TranscriptEvent.Edit(it.messageId, it.editText)) }
                            }
                            SheetAction.Retry -> {
                                onDismiss()
                                messageIdOf(shown.row)?.let { onEvent(TranscriptEvent.Retry(it)) }
                            }
                            SheetAction.SelectText -> {
                                onDismiss()
                                onSelectText(shown.row)
                            }
                            SheetAction.Share -> {
                                onDismiss()
                                onEvent(TranscriptEvent.Share(plainTextOf(shown.row)))
                            }
                            SheetAction.SaveToNotes -> {
                                onDismiss()
                                messageIdOf(shown.row)?.let { onEvent(TranscriptEvent.SaveToNotes(it, copyTextOf(shown.row))) }
                            }
                        }
                    },
                )
            }
        }
    }
}

private val SheetAction.icon: ImageVector
    get() = when (this) {
        SheetAction.Copy -> TroupeIcons.Copy
        SheetAction.CopyMarkdown -> TroupeIcons.FileCode
        SheetAction.Edit -> TroupeIcons.Edit
        SheetAction.Retry -> TroupeIcons.RotateCcw
        SheetAction.SelectText -> TroupeIcons.TextSelect
        SheetAction.Share -> TroupeIcons.Share
        SheetAction.SaveToNotes -> TroupeIcons.Note
    }

private val MenuShape = RoundedCornerShape(12.dp)
private val MenuWidth = 240.dp
private val MenuGap = 8.dp
private val MenuMargin = 16.dp

/** The scrim with the message cut out of it, and the menu placed by [menuPosition]. */
@Composable
private fun MenuLayer(
    target: MenuTarget,
    motion: MenuMotion,
    onDismiss: () -> Unit,
    content: @Composable () -> Unit,
) {
    val colors = TroupeTheme.colors
    var origin by remember { mutableStateOf(Offset.Zero) }
    val hole = target.bounds?.translate(-origin)
    val above = hole != null && hole.top > 0f
    val bars = WindowInsets.systemBars
    Layout(
        modifier = Modifier
            .fillMaxSize()
            .then(with(motion) { Modifier.menuFade() })
            .onGloballyPositioned { origin = it.positionInWindow() }
            .drawBehind {
                val scrim = colors.overlay.copy(alpha = 0.8f)
                if (hole == null) {
                    drawRect(scrim)
                } else {
                    val radius = 18.dp.toPx()
                    val path = Path().apply {
                        fillType = PathFillType.EvenOdd
                        addRect(Rect(Offset.Zero, size))
                        addRoundRect(RoundRect(hole.inflate(4.dp.toPx()), CornerRadius(radius)))
                    }
                    drawPath(path, scrim)
                }
            }
            .pointerInput(onDismiss) { detectTapGestures { onDismiss() } }
            .semantics { paneTitle = "Message actions" },
        content = {
            Column(
                Modifier
                    .width(MenuWidth)
                    .then(
                        with(motion) {
                            Modifier.menuScale(TransformOrigin(if (target.row is TranscriptRow.User) 1f else 0f, if (above) 1f else 0f))
                        },
                    )
                    .troupeShadow(TroupeTheme.shadows.md, MenuShape, colors.popover)
                    .border(TroupeHairline.Regular, colors.border, MenuShape)
                    .clip(MenuShape)
                    // Taps inside the menu stay in the menu.
                    .pointerInput(Unit) { detectTapGestures { } }
                    .padding(4.dp),
            ) { content() }
        },
    ) { measurables, constraints ->
        val menu = measurables.single().measure(Constraints(maxWidth = constraints.maxWidth, maxHeight = constraints.maxHeight))
        val position = menuPosition(
            layoutWidth = constraints.maxWidth,
            layoutHeight = constraints.maxHeight,
            menuWidth = menu.width,
            menuHeight = menu.height,
            message = hole,
            alignEnd = target.row is TranscriptRow.User,
            gap = MenuGap.roundToPx(),
            margin = MenuMargin.roundToPx(),
            topBar = bars.getTop(this),
            bottomBar = bars.getBottom(this),
        )
        layout(constraints.maxWidth, constraints.maxHeight) { menu.place(position.x, position.y) }
    }
}

/** Where the menu's top-left goes, in the layer's pixels. */
internal data class MenuPosition(val x: Int, val y: Int)

/**
 * v2 G1 places the menu above the message on its side (a prompt's menu at the end, a reply's at
 * the start), [margin] from the edge. Without room above it opens below. Without room either way it
 * goes over the message, no further than it must to stay clear of the clock ([topBar]) and the
 * navigation ([bottomBar]). With no known [message] it centres.
 */
internal fun menuPosition(
    layoutWidth: Int,
    layoutHeight: Int,
    menuWidth: Int,
    menuHeight: Int,
    message: Rect?,
    alignEnd: Boolean,
    gap: Int,
    margin: Int,
    topBar: Int = 0,
    bottomBar: Int = 0,
): MenuPosition {
    val maxX = (layoutWidth - margin - menuWidth).coerceAtLeast(0)
    val minY = maxOf(margin, topBar)
    val maxY = (layoutHeight - maxOf(margin, bottomBar) - menuHeight).coerceAtLeast(0)
    if (message == null) return MenuPosition(((layoutWidth - menuWidth) / 2).coerceAtLeast(0), ((layoutHeight - menuHeight) / 2).coerceAtLeast(0))
    val x = (if (alignEnd) layoutWidth - margin - menuWidth else margin).coerceIn(0, maxX)
    val above = message.top.toInt() - gap - menuHeight
    val below = message.bottom.toInt() + gap
    val y = when {
        above >= minY -> above
        below <= maxY -> below
        else -> {
            val onlyTheBarIsInTheWay = above < margin && below + menuHeight <= layoutHeight - margin
            (if (onlyTheBarIsInTheWay) below else above).coerceIn(minY.coerceAtMost(maxY), maxY)
        }
    }
    return MenuPosition(x, y)
}

/** v2 `.menu .r`: 44dp, 12dp sides, a 17dp muted glyph 12dp before the 15sp title, 10dp radius. */
@Composable
private fun MenuRow(title: String, icon: ImageVector, done: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(if (pressed) colors.foreground.copy(alpha = 0.06f) else colors.foreground.copy(alpha = 0f))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics { if (done) stateDescription = "Copied" }
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
    ) {
        Icon(
            if (done) TroupeIcons.Check else icon,
            contentDescription = null,
            tint = if (done) colors.success else colors.mutedForeground,
            modifier = Modifier.size(17.dp),
        )
        Text(title, style = TroupeTheme.typography.body.copy(fontSize = 15.sp, lineHeight = 20.sp), color = colors.foreground, maxLines = 1)
    }
}

/** v2 `.menu .dv`: 0.5dp `border`, 8dp in, 4dp above and below. */
@Composable
private fun MenuDivider() {
    Box(
        Modifier
            .padding(horizontal = 8.dp, vertical = 4.dp)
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

/** A message's plain text on one run of spaces (TalkBack's summary of a long-pressed message). */
internal fun quoteTextOf(row: TranscriptRow): String = plainTextOf(row).replace(WHITESPACE, " ").trim()

private val WHITESPACE = Regex("\\s+")

internal fun messageIdOf(row: TranscriptRow): String? = when (row) {
    is TranscriptRow.User -> row.messageId
    is TranscriptRow.Assistant -> row.messageId
    else -> null
}

/** The target the menu last showed; plain memory so the exit fade keeps its content. */
private class LastTarget {
    var target: MenuTarget? = null
}
