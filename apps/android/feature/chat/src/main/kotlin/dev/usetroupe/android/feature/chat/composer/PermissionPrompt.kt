package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ScrollBox
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.visible

/** The reject button: an option's id, or null to cancel the request when the agent offered no reject. */
@Immutable
data class RejectAction(val optionId: String?, val label: String)

/** The buttons of a request: one blue [primary], the standing grant [always] and [reject] beside it, and any other option as [quiet] under them. */
@Immutable
data class DecisionLayout(
    val primary: PermissionChoice?,
    val always: PermissionChoice?,
    val reject: RejectAction,
    val quiet: List<PermissionChoice>,
)

private val PermissionKind.isAllow get() = this == PermissionKind.AllowOnce || this == PermissionKind.AllowAlways
private val PermissionKind.isReject get() = this == PermissionKind.RejectOnce || this == PermissionKind.RejectAlways

/**
 * The primary is `allow_once`, else the first allow, else the first option of another kind: the
 * narrowest grant is the one blue button. Always is the first `allow_always` left over. Reject is
 * `reject_once`, else the first reject, else a cancel. The rest keep the agent's order.
 */
fun decisionLayout(options: List<PermissionChoice>): DecisionLayout {
    val primary = options.firstOrNull { it.kind == PermissionKind.AllowOnce }
        ?: options.firstOrNull { it.kind.isAllow }
        ?: options.firstOrNull { !it.kind.isReject }
    val always = options.firstOrNull { it != primary && it.kind == PermissionKind.AllowAlways }
    val rejectOption = options.firstOrNull { it.kind == PermissionKind.RejectOnce } ?: options.firstOrNull { it.kind.isReject }
    val reject = RejectAction(rejectOption?.optionId, rejectOption?.name ?: REJECT)
    val quiet = options.filter { it != primary && it != always && it != rejectOption }
    return DecisionLayout(primary, always, reject, quiet)
}

/** "Always" grants ask to confirm first; other options answer at once. */
fun PermissionChoice.needsConfirm(): Boolean = kind == PermissionKind.AllowAlways

/** Who asks and where, under the title: a sub-agent by its name, and the project when the chat has one. */
fun askingLine(request: PermissionRequest, project: String?): String? {
    val asks = request.subagent?.let { "${it.name} sub-agent asks" }
    val where = project?.let { "in $it" }
    return listOfNotNull(asks, where).joinToString(", ").ifEmpty { null }
}

private const val REJECT = "Reject"
internal const val SENDING = "Sending…"
private const val BROWSER_ALLOW = "Allow"
private const val BROWSER_DENY = "Not now"

/** An agent's own name for it ("Always allow all npm commands") is on the confirm that follows. */
internal const val ALWAYS_LABEL = "Always"
private const val BROWSER_WHY = "The agent can see and click in this browser while the chat runs. You can close it any time."

/** Taps within 400ms of a request appearing are ignored on a phone (`PermissionPrompt.tsx:33`, `:82-97`). */
const val PERMISSION_ACTIVATION_GUARD_MS = 400L

/** The host refuses a browser-ticket answer sooner than 750ms after the card shows (`acp/host_ticket.rs:35`). */
const val BROWSER_TICKET_GUARD_MS = 750L

fun permissionTapAllowed(shownAtMs: Long, nowMs: Long, guardMs: Long = PERMISSION_ACTIVATION_GUARD_MS): Boolean = nowMs - shownAtMs >= guardMs

/** A command shows six lines; the rest scrolls. */
private const val COMMAND_LINES = 6

/**
 * A tool the agent may not run on its own: the question, the command and [PermissionButtons]. [typing] folds
 * the command to one row and leaves the blue to Send. There is no dismiss: the agent waits, and the composer
 * under the card answers in your own words.
 */
@Composable
internal fun PermissionPrompt(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit, project: String? = null, typing: Boolean = false) {
    if (request.plan != null) return PlanPrompt(request, request.plan, onEvent, typing)
    val command = TroupeTheme.typography.command
    val browser = request.tool == DecisionTool.Browser
    val note = when {
        browser -> null
        request.options.isEmpty() -> "The agent gave no choices. Reject keeps this action blocked."
        else -> askingLine(request, project)
    }
    val showAll = { onEvent(ComposerEvent.ShowCommand(request.requestId)) }
    val words = remember(request.toolTitle) { commandToRead(request.toolTitle) }
    DecisionCard(
        tag = "decision-card",
        bodyMax = if (browser) CardBodyMax else with(LocalDensity.current) { (lineOf(command) * COMMAND_LINES).toDp() },
        folded = typing,
        title = { if (!browser) DecisionTitle(request.tool.question) },
        note = { note?.let { DecisionNote(it) } },
        more = { if (!browser) ShowAllRow(showAllLabel(words), showAll) },
        brief = { if (!browser) FoldedCommand(words, showAll) },
        least = { if (!browser) QuestionAndCommand(request.tool.question, words, showAll) },
        buttons = { PermissionButtons(request, onEvent, typing) },
    ) {
        if (browser) {
            ScrollBox(maxHeight = Dp.Unspecified) {
                Column(Modifier.padding(DecisionSides)) {
                    DecisionTitle(request.tool.question)
                    DecisionNote(BROWSER_WHY, Modifier.padding(top = 9.dp))
                }
            }
        } else {
            ScrollBox(Modifier.fillMaxWidth().padding(DecisionSides).testTag("decision-command"), maxHeight = Dp.Unspecified) {
                Text(words, style = command, color = TroupeTheme.colors.foreground)
            }
        }
    }
}

@Composable
internal fun ShowAllRow(label: String, onClick: () -> Unit) {
    val ink = TroupeTheme.colors.secondaryForeground
    Row(
        Modifier
            .heightIn(min = 44.dp)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .testTag("decision-show-all"),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Maximize2, contentDescription = null, tint = ink, modifier = Modifier.size(16.dp))
        Text(label, style = TroupeTheme.typography.control, color = ink)
    }
}

/**
 * What runs, with each character that shows nothing or turns the text around as its code: what is read here is
 * what is allowed. A tab stays one.
 */
internal fun commandToRead(command: String): String = command.split('\t').joinToString("\t") { visible(it) }

private fun firstLine(command: String) = command.trim().lineSequence().first().take(120)

/** The command in one row: its first line, how many there are, and all of them on a tap. */
@Composable
private fun FoldedCommand(command: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val first = firstLine(command)
    val lines = command.lineCount()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "${showAllLabel(command)}: $first" }
            .testTag("decision-brief"),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            first,
            style = TroupeTheme.typography.command,
            color = colors.foreground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Clip,
            modifier = Modifier.weight(1f).fadeEnd(),
        )
        if (lines > 1) Text("$lines lines", style = TroupeTheme.typography.listSecond, color = colors.secondaryForeground, maxLines = 1)
        Icon(TroupeIcons.Maximize2, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
    }
}

/** [FoldedCommand] with the question over it, for a room that has one row for the two: no Allow without what it is for. */
@Composable
private fun QuestionAndCommand(question: String, command: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val first = firstLine(command)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .testTag("decision-least")
            .clearAndSetSemantics { contentDescription = "$question ${showAllLabel(command)}: $first" },
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(question, style = TroupeTheme.typography.listSecond, color = colors.secondaryForeground, maxLines = 1)
            Text(
                first,
                style = TroupeTheme.typography.command,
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

private fun String.lineCount() = trimEnd('\n').count { it == '\n' } + 1

/** "Show all 37 lines", or "Show it all" for one long line. */
internal fun showAllLabel(command: String): String {
    val lines = command.lineCount()
    return if (lines > 1) "Show all $lines lines" else "Show it all"
}

/**
 * The primary, Always and Reject, then any other option on a line of its own. The others scroll when the
 * screen has no room for all of them. With [typing] none of them is blue, Send is, and they are equally wide. Once one is chosen
 * ([PermissionRequest.sent]) it says so, and none can be tapped until the computer has the answer.
 */
@Composable
internal fun PermissionButtons(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit, typing: Boolean = false) {
    val layout = remember(request.options) { decisionLayout(request.options) }
    val browser = request.tool == DecisionTool.Browser
    val gate = rememberAnswerGate(request.requestId, if (browser) BROWSER_TICKET_GUARD_MS else PERMISSION_ACTIVATION_GUARD_MS)
    fun answer(optionId: String?) = gate.answer { onEvent(ComposerEvent.RespondPermission(request.requestId, optionId)) }
    fun pick(option: PermissionChoice) {
        if (!option.needsConfirm()) return answer(option.optionId)
        gate.open { onEvent(ComposerEvent.AskAlways(request.requestId, option.optionId, option.name, request.toolTitle)) }
    }
    val sent = request.sent
    fun label(optionId: String?, name: String) = if (sent != null && sent.optionId == optionId) SENDING else name
    // Consent to a browser is Allow or Not now; the standing grant is the quieter line.
    val quiet = if (browser) listOfNotNull(layout.always) + layout.quiet else layout.quiet
    Column {
        ButtonRow(Modifier.semantics { contentDescription = "Permission options" }, equal = typing) {
            layout.primary?.let { DecisionButton(label(it.optionId, if (browser) BROWSER_ALLOW else it.name), primary = !typing, enabled = sent == null) { pick(it) } }
            layout.always?.takeIf { !browser }?.let { DecisionButton(label(it.optionId, ALWAYS_LABEL), enabled = sent == null) { pick(it) } }
            DecisionButton(label(layout.reject.optionId, if (browser) BROWSER_DENY else layout.reject.label), enabled = sent == null) {
                answer(layout.reject.optionId)
            }
        }
        QuietOptions(quiet, ::label, enabled = sent == null, onPick = ::pick, modifier = Modifier.weight(1f, fill = false))
    }
}

/** The options without a button of their own, each on a line with the agent's name for it. They scroll when there is no room for all. */
@Composable
internal fun QuietOptions(
    options: List<PermissionChoice>,
    label: (optionId: String?, name: String) -> String,
    enabled: Boolean,
    onPick: (PermissionChoice) -> Unit,
    modifier: Modifier = Modifier,
) {
    if (options.isEmpty()) return
    Column(
        modifier.leastHeight().verticalScroll(rememberScrollState()).padding(top = 8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        options.forEach { option ->
            TroupeButton(
                text = visible(label(option.optionId, option.name)),
                onClick = { onPick(option) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Phone,
                enabled = enabled,
            )
        }
    }
}

/** The whole command with line numbers, over the same buttons. [folder] is where it runs. */
@Composable
internal fun CommandSheet(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit, folder: String? = null) {
    val lines = request.toolTitle.lineCount()
    val clipboard = LocalClipboardManager.current
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = request.tool.question,
        actions = { HeaderAction(TroupeIcons.Copy, "Copy the command", onClick = { clipboard.setText(AnnotatedString(request.toolTitle)) }) },
        bodyPadding = PaddingValues(start = 20.dp, end = 20.dp, bottom = 4.dp),
        footer = { PermissionButtons(request, onEvent) },
    ) {
        val about = listOfNotNull(folder?.let { "in $it" }, if (lines > 1) "$lines lines" else null)
        if (about.isNotEmpty()) DecisionNote(about.joinToString(", "), Modifier.padding(start = 4.dp))
        NumberedLines(remember(request.toolTitle) { commandToRead(request.toolTitle) })
    }
}

/** "Always allow" asks once more, with the whole of what it is about in a box that scrolls. */
@Composable
internal fun AlwaysAllowSheet(confirm: ComposerSheet.ConfirmAlways, agentName: String, onEvent: (ComposerEvent) -> Unit) {
    val gate = rememberAnswerGate(confirm.requestId)
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = "Always allow this?",
        bodyPadding = PaddingValues(horizontal = 20.dp),
        bodySpacing = 10.dp,
        footer = {
            ButtonRow {
                DecisionButton(confirm.label, primary = true) {
                    gate.answer { onEvent(ComposerEvent.RespondPermission(confirm.requestId, confirm.optionId)) }
                }
                DecisionButton("Cancel") { onEvent(ComposerEvent.CloseSheet) }
            }
        },
    ) {
        DecisionNote("$agentName will remember it and stop asking before it does this again.", Modifier.padding(horizontal = 4.dp))
        ScrollBox(
            Modifier.fillMaxWidth().padding(bottom = 4.dp).background(TroupeTheme.colors.muted, WellShape).padding(horizontal = 14.dp, vertical = 12.dp),
            maxHeight = 156.dp,
        ) {
            Text(remember(confirm.scope) { commandToRead(confirm.scope) }, style = TroupeTheme.typography.command, color = TroupeTheme.colors.foreground)
        }
    }
}

internal val WellShape = RoundedCornerShape(14.dp)

/** One text, so it reads and wraps as the command does; each number is drawn beside its line's first row. */
@Composable
private fun NumberedLines(text: String) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.command.copy(lineHeight = 20.sp)
    val starts = remember(text) { listOf(0) + text.indices.filter { text[it] == '\n' }.map { it + 1 } }
    val measurer = rememberTextMeasurer()
    val gutter = remember(starts, style, measurer) { measurer.measure("${starts.size}", style).size.width }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        text,
        style = style,
        color = colors.foreground,
        onTextLayout = { layout = it },
        modifier = Modifier
            .fillMaxWidth()
            .testTag("command-lines")
            .drawWithCache {
                val numbers = starts.indices.map { measurer.measure("${it + 1}", style.copy(color = colors.mutedForeground)) }
                onDrawBehind {
                    // A new text is laid out before it is drawn, but this block can still hold the old one's starts.
                    val lines = layout?.takeIf { it.layoutInput.text.text == text } ?: return@onDrawBehind
                    numbers.forEachIndexed { i, number ->
                        drawText(number, topLeft = Offset((gutter - number.size.width).toFloat(), lines.getLineTop(lines.getLineForOffset(starts[i]))))
                    }
                }
            }
            .padding(start = with(LocalDensity.current) { gutter.toDp() } + 14.dp),
    )
}
