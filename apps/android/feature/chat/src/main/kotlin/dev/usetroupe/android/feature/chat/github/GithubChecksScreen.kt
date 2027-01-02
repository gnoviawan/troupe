package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.feature.chat.files.GitText

/**
 * A pull request's checks: each failed job's last log lines in mono on the terminal surface, with Copy,
 * then the other checks behind one row. Hand to an agent opens a new chat with the failed log.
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
        PageHeader(title = state.title, onBack = { onEvent(GithubChecksEvent.Back) }, line = state.line(colors.destructive)) {
            state.url?.let { url -> HeaderAction(TroupeIcons.ExternalLink, "Open on GitHub", onClick = { onEvent(GithubChecksEvent.OpenUrl(url)) }) }
        }
        state.away?.let { RowNote(it) }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (val body = state.body) {
                GithubChecksBody.Loading -> PageLoading("Loading checks")
                is GithubChecksBody.Failed -> PageNote(body.message, action = "Try again".takeIf { body.retry }, live = true) { onEvent(GithubChecksEvent.Refresh) }
                is GithubChecksBody.Ready ->
                    if (body.failed.isEmpty() && body.others == null) {
                        PageNote(body.empty ?: "This pull request has no checks.")
                    } else {
                        ChecksList(body = body, onEvent = onEvent)
                    }
            }
        }
        if (state.canHandOff) {
            GithubDock {
                Text(
                    text = "Opens a new chat with this log",
                    style = GitText.meta,
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(start = 8.dp, bottom = 8.dp),
                )
                TroupeButton(
                    text = HAND_OFF,
                    onClick = { onEvent(GithubChecksEvent.AskToFix) },
                    size = TroupeButtonSize.Phone,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}

/** `Failed · CI · #128`, the first word in [failed] when it is one. */
private fun GithubChecksUiState.line(failed: Color): AnnotatedString? = subtitle?.let { words ->
    buildAnnotatedString {
        append(words)
        if (subtitleTone == CheckTone.Failed) addStyle(SpanStyle(color = failed), 0, words.substringBefore(" ·").length)
    }
}

@Composable
private fun ChecksList(body: GithubChecksBody.Ready, onEvent: (GithubChecksEvent) -> Unit) {
    val single = body.failed.size == 1
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        body.failed.forEach { check ->
            item(key = "label:${check.name}") {
                SectionLabel(
                    if (single) "Last lines of the job log" else check.name,
                    end = (if (check.copied) "Copied" else "Copy").takeIf { check.log is GithubLogUi.Ready },
                    onEndClick = { onEvent(GithubChecksEvent.CopyLog(check.name)) },
                )
            }
            item(key = "log:${check.name}") { LogCard(check.log) }
        }
        body.others?.let { others ->
            item(key = "others-label") { SectionLabel("Other checks") }
            item(key = "others") { OtherChecks(others = others, onToggle = { onEvent(GithubChecksEvent.ToggleOthers) }) }
        }
    }
}

/** The log tail in mono on the terminal surface, one line each, the failing line on the removed-line wash. */
@Composable
private fun LogCard(log: GithubLogUi) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(12.dp)
    Column(
        Modifier
            .padding(start = 20.dp, end = 20.dp, top = 4.dp)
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

/** The checks that did not fail, in one row that opens to a row each. */
@Composable
private fun OtherChecks(others: GithubOtherChecksUi, onToggle: () -> Unit) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth()) {
        SheetRow(
            title = others.summary,
            subtitle = others.names,
            leading = { CheckToneIcon(others.tone, size = 20.dp) },
            end = {
                Icon(
                    TroupeIcons.ChevronDown,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.size(18.dp).rotate(if (others.expanded) 180f else 0f),
                )
            },
            onClick = onToggle,
            modifier = Modifier.semantics { stateDescription = if (others.expanded) "Expanded" else "Collapsed" },
        )
        if (others.expanded) {
            others.rows.forEach { row -> SheetRow(title = row.name, leading = { CheckToneIcon(row.tone, size = 16.dp) }, value = row.word) }
        }
    }
}
