package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.feature.chat.files.GitMetaDot
import dev.usetroupe.android.feature.chat.files.GitNote
import dev.usetroupe.android.feature.chat.files.GitSectionLabel
import dev.usetroupe.android.feature.chat.files.GitText
import dev.usetroupe.android.feature.chat.files.cardSegment
import dev.usetroupe.android.feature.chat.work.pressFill

/**
 * A pull request's checks (`g-checks`): each failed job's last log lines in mono on the terminal
 * surface, with Copy, then the other checks folded into one row. Ask an agent to fix opens a new
 * chat with the failed log.
 */
@Composable
fun GithubChecksScreen(state: GithubChecksUiState, onEvent: (GithubChecksEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding()
            .navigationBarsPadding()
            .testTag("github-checks"),
    ) {
        ChecksTopBar(state = state, onEvent = onEvent)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (val body = state.body) {
                GithubChecksBody.Loading -> GithubLoading("Loading checks")
                is GithubChecksBody.Failed -> GithubFailed(body.message, onRetry = { onEvent(GithubChecksEvent.Refresh) })
                is GithubChecksBody.Ready ->
                    if (body.failed.isEmpty() && body.others == null) {
                        GitNote(body.empty ?: "This pull request has no checks.")
                    } else {
                        ChecksList(body = body, onEvent = onEvent)
                    }
            }
        }
        if (state.canAskToFix) {
            GithubDock {
                Row(
                    Modifier.fillMaxWidth().padding(start = 2.dp, end = 2.dp, bottom = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(TroupeIcons.MessageSquare, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(15.dp))
                    Text(text = "Opens a new chat with this log", style = GitText.meta, color = colors.mutedForeground)
                }
                TroupeButton(
                    text = "Ask an agent to fix",
                    onClick = { onEvent(GithubChecksEvent.AskToFix) },
                    leadingIcon = TroupeIcons.Bot,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}

/** Back, the job's name over `● Failed · CI · #128`, and the external link when the job has a page. */
@Composable
private fun ChecksTopBar(state: GithubChecksUiState, onEvent: (GithubChecksEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(horizontal = 4.dp)
            .hairlineBottom(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(icon = TroupeIcons.ArrowLeft, contentDescription = "Back", onClick = { onEvent(GithubChecksEvent.Back) }, size = 48.dp)
        Column(Modifier.weight(1f).padding(end = if (state.url == null) 12.dp else 0.dp)) {
            Text(
                text = state.title,
                style = type.sheetRowTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            state.subtitle?.let { Subtitle(text = it, failed = state.subtitleTone == CheckTone.Failed) }
        }
        state.url?.let { url ->
            TroupeIconButton(
                icon = TroupeIcons.ExternalLink,
                contentDescription = "Open on GitHub",
                onClick = { onEvent(GithubChecksEvent.OpenUrl(url)) },
                size = 48.dp,
                iconSize = 20.dp,
                tint = colors.secondaryForeground,
            )
        }
    }
}

/** The subtitle's parts joined with dimmed dots; a failed job's first word is destructive behind its dot. */
@Composable
private fun Subtitle(text: String, failed: Boolean) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val parts = text.split(" · ")
    Row(
        Modifier.semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (failed) Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
        parts.forEachIndexed { index, part ->
            if (index > 0) GitMetaDot()
            Text(
                text = part,
                style = type.sheetRowSubtitle,
                color = if (failed && index == 0) colors.destructive else colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = if (index == parts.lastIndex) Modifier.weight(1f, fill = false) else Modifier,
            )
        }
    }
}

@Composable
private fun ChecksList(body: GithubChecksBody.Ready, onEvent: (GithubChecksEvent) -> Unit) {
    val single = body.failed.size == 1
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        body.failed.forEach { check ->
            item(key = "label:${check.name}") {
                GitSectionLabel(if (single) "Last lines of the job log" else check.name) {
                    if (check.log is GithubLogUi.Ready) {
                        CopyAction(copied = check.copied, onClick = { onEvent(GithubChecksEvent.CopyLog(check.name)) })
                    }
                }
            }
            item(key = "log:${check.name}") { LogCard(check.log) }
        }
        body.others?.let { others ->
            item(key = "others-label") { GitSectionLabel("Other checks") }
            item(key = "others") { OtherChecks(others = others, onToggle = { onEvent(GithubChecksEvent.ToggleOthers) }) }
        }
    }
}

/** `Copy` beside the log heading; it reads `Copied` once the log is on the clipboard. */
@Composable
private fun CopyAction(copied: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) {
                contentDescription = if (copied) "Log copied" else "Copy log"
                liveRegion = LiveRegionMode.Polite
            }
            .padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            if (copied) TroupeIcons.Check else TroupeIcons.Copy,
            contentDescription = null,
            tint = colors.secondaryForeground,
            modifier = Modifier.size(15.dp),
        )
        Text(text = if (copied) "Copied" else "Copy", style = GitText.action, color = colors.secondaryForeground, maxLines = 1)
    }
}

/** `.g-log`: the log tail in mono on the terminal surface, one line each, the failing line on the removed-line wash. */
@Composable
private fun LogCard(log: GithubLogUi) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(12.dp)
    Column(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .background(if (colors.isDark) colors.terminalBg else colors.background, shape)
            .border(TroupeHairline.Thin, colors.border, shape)
            .clip(shape)
            .padding(vertical = 8.dp),
    ) {
        when (log) {
            GithubLogUi.None -> LogNote("This check is not a GitHub Actions job, so there is no log to show.")
            GithubLogUi.Loading -> Box(Modifier.fillMaxWidth().heightIn(min = 64.dp), contentAlignment = Alignment.Center) {
                TroupeSpinner(size = 16.dp, tint = colors.mutedForeground, modifier = Modifier.semantics { contentDescription = "Loading the log" })
            }
            is GithubLogUi.Failed -> Text(
                text = log.message,
                style = GitText.meta,
                color = colors.destructive,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
            )
            is GithubLogUi.Ready -> {
                if (log.truncated) LogNote("(truncated)")
                log.lines.forEach { LogLine(it) }
            }
        }
    }
}

@Composable
private fun LogNote(text: String) {
    Text(
        text = text,
        style = GithubItemText.log,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp),
    )
}

@Composable
private fun LogLine(line: GithubLogLine) {
    val colors = TroupeTheme.colors
    val wash = line.tone == LogTone.FailedLine
    Text(
        text = logInk(line, colors),
        style = GithubItemText.log,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier
            .fillMaxWidth()
            .then(if (wash) Modifier.background(colors.destructive.copy(alpha = 0.1f)) else Modifier)
            .padding(horizontal = 12.dp),
    )
}

/** A passed line greens only its leading tick; the rest of the line stays plain. */
private fun logInk(line: GithubLogLine, colors: TroupeColors): AnnotatedString {
    val plain = colors.secondaryForeground
    return when (line.tone) {
        LogTone.Plain -> AnnotatedString(line.text, SpanStyle(color = plain))
        LogTone.Muted -> AnnotatedString(line.text, SpanStyle(color = colors.mutedForeground))
        LogTone.FailedLine, LogTone.Error -> AnnotatedString(line.text, SpanStyle(color = colors.destructive))
        LogTone.Passed -> buildAnnotatedString {
            val tick = line.text.indexOf('✓')
            if (tick < 0) {
                withStyle(SpanStyle(color = colors.success)) { append(line.text) }
            } else {
                withStyle(SpanStyle(color = plain)) { append(line.text, 0, tick) }
                withStyle(SpanStyle(color = colors.success)) { append('✓') }
                withStyle(SpanStyle(color = plain)) { append(line.text, tick + 1, line.text.length) }
            }
        }
    }
}

/** The checks that did not fail, in one row (`3 passed · lint, unit, build`) that expands to a row each. */
@Composable
private fun OtherChecks(others: GithubOtherChecksUi, onToggle: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Column(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .cardSegment(),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .background(pressFill(interaction))
                .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onToggle)
                .semantics(mergeDescendants = true) {
                    contentDescription = "${others.summary}, ${others.names}"
                    stateDescription = if (others.expanded) "Expanded" else "Collapsed"
                }
                .heightIn(min = 56.dp)
                .padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) { CheckToneIcon(others.tone, size = 20.dp) }
            Text(text = others.summary, style = GithubItemText.row, color = colors.foreground, maxLines = 1)
            Text(
                text = others.names,
                style = GithubItemText.value,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
                textAlign = TextAlign.End,
            )
            Icon(
                TroupeIcons.ChevronDown,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(16.dp).rotate(if (others.expanded) 180f else 0f),
            )
        }
        if (others.expanded) {
            others.rows.forEach { row -> OtherCheckRow(row) }
        }
    }
}

@Composable
private fun OtherCheckRow(row: GithubCheckRowUi) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border, TroupeHairline.Thin, startInset = 46.dp)
            .semantics(mergeDescendants = true) {}
            .heightIn(min = 48.dp)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) { CheckToneIcon(row.tone, size = 16.dp) }
        Text(
            text = row.name,
            style = GithubItemText.row,
            color = colors.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Text(text = row.word, style = GithubItemText.value, color = colors.mutedForeground, maxLines = 1)
    }
}
