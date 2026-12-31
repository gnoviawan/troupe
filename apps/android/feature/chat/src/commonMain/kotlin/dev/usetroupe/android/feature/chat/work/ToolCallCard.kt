package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ShimmerText
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.feature.chat.transcript.media.ReplyAttachments

/** Hugeicons per tool icon name (`ICONS`, `ToolCallCard.tsx:63-79`). */
internal fun ToolIconName.vector(): ImageVector = when (this) {
    ToolIconName.Read -> TroupeIcons.FileText
    ToolIconName.Create -> TroupeIcons.FilePlus
    ToolIconName.Edit -> TroupeIcons.FilePen
    ToolIconName.Delete -> TroupeIcons.Trash2
    ToolIconName.Move -> TroupeIcons.FolderInput
    ToolIconName.Search -> TroupeIcons.Search
    ToolIconName.Execute -> TroupeIcons.TerminalSquare
    ToolIconName.Think -> TroupeIcons.Brain
    ToolIconName.Fetch -> TroupeIcons.Globe
    ToolIconName.Switch -> TroupeIcons.Shuffle
    ToolIconName.Agent -> TroupeIcons.Bot
    ToolIconName.Question -> TroupeIcons.HelpCircle
    ToolIconName.Chat -> TroupeIcons.MessageSquare
    ToolIconName.Mcp -> TroupeIcons.Plug
    ToolIconName.Skill -> TroupeIcons.Sparkles
    ToolIconName.Tool -> TroupeIcons.Wrench
    ToolIconName.Stopped -> TroupeIcons.Square
}

/** Kinds whose path is worth offering to open (`FILE_OPEN_KINDS`, `ToolCallCard.tsx:220`). */
private val FILE_OPEN_KINDS = setOf("read", "edit", "delete", "move")

/**
 * One tool call: a 44dp row (icon, label, diff stat or meta, duration, alert, chevron, open file)
 * whose tap reveals the result. Edits draw their diff blocks inline above it. Running labels
 * shimmer in the present tense; a finished command still running reads "Running in background"
 * (`ToolCallCard.tsx`).
 */
@Composable
fun ToolCallCard(call: WorkToolCall, modifier: Modifier = Modifier, initiallyOpen: Boolean = false) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val env = LocalWorkEnvironment.current
    val content = call.content
    val inlineDiff = content.any { it is ToolCallContent.Diff }
    val resultText = if (content.isNotEmpty()) "" else readableOutput(call.rawOutput)
    val terminalOutput = call.terminalOutput.orEmpty()
    val detailItems = if (inlineDiff) content.filter { it !is ToolCallContent.Diff } else content
    val hasDetail = detailItems.isNotEmpty() || (!inlineDiff && resultText.isNotEmpty()) || terminalOutput.isNotEmpty()
    val failed = call.status == ToolCallStatus.Failed
    val running = call.isRunning
    val background = env.backgroundByToolCall[call.toolCallId]
    val inBackground = background?.takeIf { it.state == BackgroundCommandState.Running }
    val summary = describeToolCall(call)
    val label = "${summary.verb} ${summary.primary}".trim()
    val openFilePath = if (env.canOpenFiles && call.kind?.value in FILE_OPEN_KINDS) toolCallPath(call) else null
    val durationMs = if (call.observedEndedAt != null && call.timestamp != null) call.observedEndedAt - call.timestamp else null

    var open by rememberSaveable(call.toolCallId) { mutableStateOf(initiallyOpen) }

    Column(modifier.fillMaxWidth()) {
        if (inlineDiff) {
            Column(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) {
                content.forEach { item ->
                    if (item is ToolCallContent.Diff) {
                        EditDiffBlock(
                            item,
                            running = running,
                            failed = failed,
                            onOpenFile = if (env.canOpenFiles) { path, line -> env.onEvent(WorkEvent.OpenFile(path, line)) } else null,
                        )
                    }
                }
            }
            // A diff with nothing else to show is the whole card.
            if (!hasDetail) return@Column
        }
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = ChatRowMinHeight).padding(horizontal = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val summaryModifier = Modifier
                .weight(1f)
                .heightIn(min = ChatRowMinHeight)
                .then(
                    if (hasDetail) {
                        Modifier
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                            ) { open = !open }
                            .semantics { stateDescription = if (open) "Expanded" else "Collapsed" }
                    } else {
                        Modifier
                    },
                )
            Row(summaryModifier, horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                if (inBackground != null) {
                    TroupeSpinner(size = 13.dp)
                    Text(
                        text = buildAnnotatedString {
                            withStyle(SpanStyle(color = colors.mutedForeground)) { append("Running in background ") }
                            withStyle(SpanStyle(color = colors.foreground, fontWeight = FontWeight.Medium)) {
                                append(inBackground.command ?: summary.primary)
                            }
                        },
                        style = type.row,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                } else {
                    Icon(
                        imageVector = toolIconName(call).vector(),
                        contentDescription = null,
                        tint = if (failed) colors.destructive else colors.mutedForeground,
                        modifier = Modifier.size(13.dp),
                    )
                    Box(Modifier.weight(1f)) {
                        if (running) {
                            ShimmerText(text = "$label…", style = type.row)
                        } else {
                            Text(
                                text = buildAnnotatedString {
                                    if (summary.verb.isNotEmpty()) {
                                        withStyle(SpanStyle(color = colors.mutedForeground)) { append("${summary.verb} ") }
                                    }
                                    withStyle(
                                        SpanStyle(
                                            color = if (failed) colors.destructive else colors.foreground,
                                            fontWeight = FontWeight.Medium,
                                        ),
                                    ) { append(summary.primary) }
                                },
                                style = type.row,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    val stat = summary.diffStat.takeIf { call.kind?.value == "edit" }
                    if (stat != null) {
                        DiffStat(stat.added, stat.removed, alwaysShowAdded = true)
                    } else if (summary.detail != null) {
                        Text(summary.detail, style = type.numeric, color = colors.mutedForeground, maxLines = 1, softWrap = false)
                    }
                }
            }
            val elapsed = when {
                background != null -> formatStepDuration((background.endedAtMs ?: env.nowMs) - background.startedAtMs)
                durationMs != null -> formatToolDuration(durationMs)
                else -> null
            }
            if (elapsed != null) {
                Text(
                    text = elapsed,
                    style = type.numeric,
                    color = colors.mutedForeground,
                    textAlign = TextAlign.End,
                    maxLines = 1,
                    modifier = Modifier.widthIn(min = 36.dp),
                )
            }
            if (failed) {
                Icon(TroupeIcons.AlertCircle, contentDescription = "Failed", tint = colors.destructive, modifier = Modifier.size(12.dp))
            }
            if (hasDetail) DisclosureChevron(open, tint = colors.mutedForeground)
            if (openFilePath != null) {
                OpenFileButton { env.onEvent(WorkEvent.OpenFile(openFilePath)) }
            }
        }
        val answerLine = call.answerLine
        if (answerLine != null) {
            Text(
                text = if (call.answerCancelled) {
                    buildAnnotatedString { withStyle(SpanStyle(color = colors.mutedForeground)) { append(answerLine) } }
                } else {
                    buildAnnotatedString {
                        withStyle(SpanStyle(color = colors.mutedForeground)) { append("Answered ") }
                        withStyle(SpanStyle(color = colors.foreground, fontWeight = FontWeight.Medium)) { append(answerLine) }
                    }
                },
                style = type.row,
                modifier = Modifier
                    .padding(start = 16.dp)
                    .fillMaxWidth()
                    .startRule(colors.border.copy(alpha = 0.5f))
                    .padding(start = 8.dp, end = 8.dp, bottom = 6.dp),
            )
        }
        if (hasDetail) {
            ChatCollapse(open) {
                ToolCallDetail(call, detailItems, resultText, terminalOutput)
            }
        }
    }
}

/** `IconActionButton label="Open file"`: 44dp, a 14dp external-link glyph, press fill on touch. */
@Composable
private fun OpenFileButton(onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(ChatRowMinHeight)
            .background(if (pressed) colors.foreground.copy(alpha = 0.06f) else colors.foreground.copy(alpha = 0f), TroupeRadii.MdShape)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Open file" },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            TroupeIcons.ExternalLink,
            contentDescription = null,
            tint = if (pressed) colors.foreground else colors.mutedForeground,
            modifier = Modifier.size(14.dp),
        )
    }
}

/**
 * The open card's body: 16dp in, a 1dp rule, then each result as text or a mono block that
 * scrolls past 288dp (`ToolCallDetail`, `ToolCallCard.tsx:266-286`).
 */
@Composable
private fun ToolCallDetail(call: WorkToolCall, detailItems: List<ToolCallContent>, resultText: String, terminalOutput: String) {
    val colors = TroupeTheme.colors
    Column(
        modifier = Modifier
            .padding(start = 16.dp)
            .fillMaxWidth()
            .startRule(colors.border.copy(alpha = 0.5f))
            .padding(start = 8.dp, end = 8.dp, top = 6.dp, bottom = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        val pictures = remember(call.content) { callPictures(call) }
        if (pictures.isNotEmpty()) ReplyAttachments(pictures)
        val exitCode = call.terminalExitCode
        when {
            detailItems.isNotEmpty() -> detailItems.forEach { item ->
                when (item) {
                    is ToolCallContent.Content -> item.textBlock()?.let { text ->
                        if (call.kind?.value == "read") {
                            ResultBlock(text)
                        } else {
                            Text(text, style = TroupeTheme.typography.row, color = colors.foreground.copy(alpha = 0.9f))
                        }
                    }
                    is ToolCallContent.Terminal -> {
                        Text(
                            text = "Terminal ${item.terminalId}" + if (exitCode != null) " · exit $exitCode" else "",
                            style = TroupeTheme.typography.row,
                            color = colors.mutedForeground,
                            modifier = Modifier
                                .fillMaxWidth()
                                .border(1.dp, colors.border.copy(alpha = 0.4f), TroupeRadii.SmShape)
                                .padding(horizontal = 8.dp, vertical = 4.dp),
                        )
                        if (terminalOutput.isNotEmpty()) ResultBlock(terminalOutput)
                    }
                    is ToolCallContent.Unknown -> extractItemText(item)?.let {
                        Text(it, style = TroupeTheme.typography.row, color = colors.foreground.copy(alpha = 0.9f))
                    }
                    is ToolCallContent.Diff -> Unit
                }
            }
            resultText.isNotEmpty() -> ResultBlock(resultText)
            terminalOutput.isNotEmpty() -> ResultBlock(if (exitCode == null) terminalOutput else "$terminalOutput\nexit $exitCode")
        }
    }
}

/** A mono result block: radius 4, 40% border, 60% background, wraps, scrolls past 288dp. */
@Composable
private fun ResultBlock(text: String) {
    val colors = TroupeTheme.colors
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(max = 288.dp)
            .border(1.dp, colors.border.copy(alpha = 0.4f), TroupeRadii.SmShape)
            .background(colors.background.copy(alpha = 0.6f), TroupeRadii.SmShape)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 8.dp, vertical = 6.dp),
    ) {
        Text(
            text = text,
            style = TroupeTheme.typography.code.copy(lineHeight = 24.4.sp),
            color = colors.foreground.copy(alpha = 0.9f),
        )
    }
}
