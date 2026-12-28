package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeToast
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.feature.chat.files.GitText
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse

/**
 * A pull request or an issue. A pull request reads top to bottom like a decision: the state pill, the
 * title and refs, changes, checks, the merge button and auto-merge, then the conversation. Both end in
 * the same two buttons, Comment and Hand to an agent. Sheets draw last so system back closes them first.
 */
@Composable
fun GithubItemScreen(state: GithubItemUiState, onEvent: (GithubItemEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    // The ⋯ menu is a transient view choice with no effect outside this screen.
    var menuOpen by remember { mutableStateOf(false) }
    val readOnly = state.blocked != null
    val body = state.body
    Box(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .testTag("github-item"),
    ) {
        Column(
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .imePadding(),
        ) {
            PageHeader(title = state.title, onBack = { onEvent(GithubItemEvent.Back) }, line = state.repo) {
                HeaderAction(TroupeIcons.MoreHorizontal, "More actions", onClick = { menuOpen = true })
            }
            state.blocked?.let { RowNote(it) }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (body) {
                    GithubItemBody.Loading -> GithubLoading(if (state.kind == GithubItemKind.Pr) "Loading pull request" else "Loading issue")
                    is GithubItemBody.Failed -> GithubFailed(body.message, onRetry = if (body.retry) ({ onEvent(GithubItemEvent.Refresh) }) else null)
                    is GithubItemBody.Pr -> PrBody(pr = body.pr, readOnly = readOnly, onEvent = onEvent)
                    is GithubItemBody.Issue -> IssueBody(issue = body.issue)
                }
                TroupeToast(
                    toast = state.toast,
                    onGone = { onEvent(GithubItemEvent.DismissToast) },
                    onAction = { onEvent(GithubItemEvent.Undo) },
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp).testTag("github-toast"),
                )
            }
            when (body) {
                // Merging is the blue button of a page that has it.
                is GithubItemBody.Pr -> ItemDock(state, handOffIsPrimary = body.pr.merge == null, onEvent = onEvent)
                is GithubItemBody.Issue -> ItemDock(state, handOffIsPrimary = true, onEvent = onEvent)
                else -> Unit
            }
        }
        SheetHost(menuOpen.takeIf { it }) {
            ItemMenuSheet(state = state, readOnly = readOnly, onDismiss = { menuOpen = false }, onEvent = onEvent)
        }
        SheetHost(state.handOffs) { HandOffSheet(handOffs = it, onEvent = onEvent) }
        SheetHost(state.mergeSheet) { MergeSheet(sheet = it, readOnly = readOnly, onEvent = onEvent) }
        SheetHost(state.composer) { ComposerSheet(composer = it, readOnly = readOnly, onEvent = onEvent) }
    }
}

@Composable
private fun PrBody(pr: GithubPrUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item(key = "header") { ItemHeader(header = pr.header, refs = pr.headRef to pr.baseRef) }
        pr.changes?.let { changes -> item(key = "changes") { ChangesRow(changes) } }
        pr.checks?.let { checks ->
            item(key = "checks") {
                SheetRow(
                    title = "Checks",
                    leading = { CheckToneIcon(checks.tone, size = 20.dp) },
                    value = checks.summary,
                    chevron = true,
                    onClick = { onEvent(GithubItemEvent.OpenChecks) },
                )
            }
        }
        pr.mergeReason?.let { reason ->
            item(key = "why") {
                RowNote(reason)
            }
        }
        pr.merge?.let { merge ->
            item(key = "merge") { MergeRow(merge = merge, readOnly = readOnly, onEvent = onEvent) }
            item(key = "auto-merge") { AutoMergeRow(merge = merge, readOnly = readOnly, onEvent = onEvent) }
        }
        item(key = "conversation") { SectionLabel("Conversation") }
        conversation(body = pr.body, comments = pr.comments)
    }
}

@Composable
private fun IssueBody(issue: GithubIssueUi) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item(key = "header") { ItemHeader(header = issue.header, refs = null) }
        if (issue.body.isNotBlank()) {
            item(key = "body") {
                AgentProse(
                    markdown = issue.body,
                    streaming = false,
                    filePathLinks = false,
                    modifier = Modifier.fillMaxWidth().padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 4.dp, bottom = 4.dp),
                )
            }
        }
        item(key = "comments-label") {
            SectionLabel("Comments", count = issue.comments.size.takeIf { it > 0 })
        }
        if (issue.comments.isEmpty()) item(key = "no-comments") { RowNote("No comments yet.") }
        items(issue.comments, key = { "c:${it.id}" }) { CommentRow(it) }
    }
}

/** The PR body as the first entry under Conversation, then the comments. */
private fun LazyListScope.conversation(body: String, comments: List<GithubCommentUi>) {
    if (body.isNotBlank()) {
        item(key = "body") {
            AgentProse(
                markdown = body,
                streaming = false,
                filePathLinks = false,
                modifier = Modifier.fillMaxWidth().padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, bottom = 10.dp),
            )
        }
    }
    items(comments, key = { "c:${it.id}" }) { CommentRow(it) }
}

/** `4 files changed  +13 −1`: no chevron, since no route lists a PR's files. */
@Composable
private fun ChangesRow(changes: GithubChangesUi) {
    val colors = TroupeTheme.colors
    val files = if (changes.files == 1L) "1 file changed" else "${changes.files} files changed"
    SheetRow(
        title = files,
        icon = TroupeIcons.FileDiff,
        value = buildAnnotatedString {
            withStyle(SpanStyle(color = colors.diffAddedForeground)) { append("+${changes.added}") }
            append("  ")
            withStyle(SpanStyle(color = colors.destructive)) { append("−${changes.removed}") }
        },
        modifier = Modifier.clearAndSetSemantics {
            contentDescription = "$files, ${changes.added} lines added, ${changes.removed} lines removed"
        },
    )
}

/** The big merge button and the cog that opens the merge sheet. */
@Composable
private fun MergeRow(merge: GithubMergeUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BusyButton(
            label = merge.label,
            icon = TroupeIcons.GitMerge,
            busy = merge.busy,
            enabled = merge.enabled && !merge.busy && !readOnly,
            variant = TroupeButtonVariant.Primary,
            onClick = { onEvent(GithubItemEvent.Merge) },
            modifier = Modifier.weight(1f),
        )
        TroupeButton(
            onClick = { onEvent(GithubItemEvent.MergeSheet(true)) },
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.Icon,
            enabled = !readOnly && !merge.busy,
        ) {
            Icon(TroupeIcons.Settings, contentDescription = "Merge options", tint = LocalContentColor.current, modifier = Modifier.size(18.dp))
        }
    }
}

@Composable
private fun AutoMergeRow(merge: GithubMergeUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    SheetSwitchRow(
        title = "Auto-merge when checks pass",
        checked = merge.autoMerge,
        onCheckedChange = { onEvent(GithubItemEvent.AutoMerge(it)) },
        icon = TroupeIcons.Clock,
        enabled = merge.autoMergeEnabled && !readOnly,
    )
}

/** Initials, `author · age`, and the comment drawn with the chat's markdown. */
@Composable
private fun CommentRow(comment: GithubCommentUi) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 4.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.clearAndSetSemantics {}) { Initials(comment.initials, size = 28.dp) }
        Column(Modifier.weight(1f)) {
            Row(
                Modifier.semantics(mergeDescendants = true) {},
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = comment.author,
                    style = GitText.meta.copy(fontWeight = FontWeight.Medium),
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Text(text = comment.age, style = GitText.meta, color = colors.mutedForeground, maxLines = 1)
            }
            AgentProse(
                markdown = comment.body,
                streaming = false,
                filePathLinks = false,
                modifier = Modifier.fillMaxWidth().padding(top = 2.dp),
            )
        }
    }
}

/** Comment and Hand to an agent, in the same place on a pull request and an issue. */
@Composable
private fun ItemDock(state: GithubItemUiState, handOffIsPrimary: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    GithubDock {
        ButtonRow {
            TroupeButton(
                text = "Comment",
                onClick = { onEvent(GithubItemEvent.Composer(true)) },
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Phone,
                enabled = state.blocked == null,
            )
            TroupeButton(
                text = HAND_OFF,
                onClick = { onEvent(GithubItemEvent.HandOffSheet(true)) },
                variant = if (handOffIsPrimary) TroupeButtonVariant.Primary else TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Phone,
                enabled = state.canHandOff,
            )
        }
    }
}

internal const val HAND_OFF = "Hand to an agent"

/** The bottom dock over a top hairline, on the page background. */
@Composable
internal fun GithubDock(content: @Composable ColumnScope.() -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .background(colors.background)
            .hairlineTop(colors.border, TroupeHairline.Thin)
            .padding(start = 20.dp, end = 20.dp, top = 10.dp, bottom = 12.dp),
        content = content,
    )
}

/** A button whose icon turns into a spinner while its write runs. */
@Composable
internal fun BusyButton(
    label: String,
    icon: ImageVector,
    busy: Boolean,
    enabled: Boolean,
    variant: TroupeButtonVariant,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    TroupeButton(onClick = onClick, modifier = modifier, variant = variant, size = TroupeButtonSize.Phone, enabled = enabled) {
        if (busy) {
            TroupeSpinner(size = 16.dp, tint = LocalContentColor.current)
        } else {
            Icon(icon, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(16.dp))
        }
        Text(text = label, style = LocalTextStyle.current, color = LocalContentColor.current)
    }
}

/** A check's result as a glyph: passed a success check, failed a destructive cross, running a muted spinner. */
@Composable
internal fun CheckToneIcon(tone: CheckTone?, size: Dp) {
    val colors = TroupeTheme.colors
    // The glyphs differ in size and the words beside them start at one edge.
    Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
        when (tone) {
            CheckTone.Passed -> Icon(TroupeIcons.CircleCheck, contentDescription = null, tint = colors.success, modifier = Modifier.size(size))
            CheckTone.Failed -> Icon(TroupeIcons.XCircle, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(size))
            CheckTone.Running -> TroupeSpinner(size = size * 0.8f, tint = colors.mutedForeground)
            CheckTone.Skipped -> Icon(TroupeIcons.CircleMinus, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(size))
            null -> Icon(TroupeIcons.Circle, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(size))
        }
    }
}

/** A muted spinner in the middle of the free space, labelled for TalkBack. */
@Composable
internal fun GithubLoading(label: String) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        TroupeSpinner(size = 20.dp, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.semantics { contentDescription = label })
    }
}

/** Why there is nothing here, in words, and Try again where that can help. */
@Composable
internal fun GithubFailed(message: String, onRetry: (() -> Unit)?) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxSize()
            .padding(horizontal = 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = message,
            style = TroupeTheme.typography.body,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
        if (onRetry != null) {
            TroupeButton(text = "Try again", onClick = onRetry, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
        }
    }
}

/** An item state's glyph, ink and solid pill colours (docs/design/status.md "GitHub items"). */
internal data class GlyphLook(val icon: ImageVector, val fill: Color, val onFill: Color)

internal fun GithubGlyph.look(colors: TroupeColors): GlyphLook = when (this) {
    GithubGlyph.PrOpen -> GlyphLook(TroupeIcons.GitPullRequest, colors.successFill, colors.successForeground)
    GithubGlyph.IssueOpen -> GlyphLook(TroupeIcons.CircleDot, colors.successFill, colors.successForeground)
    GithubGlyph.PrMerged -> GlyphLook(TroupeIcons.GitMerge, colors.doneFill, colors.doneForeground)
    GithubGlyph.IssueDone -> GlyphLook(TroupeIcons.CircleCheck, colors.doneFill, colors.doneForeground)
    GithubGlyph.PrClosed -> GlyphLook(TroupeIcons.GitPullRequestClosed, colors.destructiveFill, colors.destructiveForeground)
    GithubGlyph.PrDraft -> GlyphLook(TroupeIcons.GitPullRequestDraft, colors.mutedForeground, colors.background)
    GithubGlyph.IssueNotPlanned -> GlyphLook(TroupeIcons.CircleMinus, colors.mutedForeground, colors.background)
}

/** Text roles the GitHub item screens add to [GitText]. */
internal object GithubItemText {
    private val base = TroupeTypography.Default
    val title: TextStyle = base.row.copy(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-0.2).sp)
    val pill: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium)
    val ref: TextStyle = base.code.copy(fontSize = 12.5.sp, lineHeight = 18.sp)
    val row: TextStyle = base.row.copy(fontSize = 15.sp, lineHeight = 21.sp)
    val value: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp, fontFeatureSettings = INTER_NUMERIC_FEATURES)
    val avatar: TextStyle = base.row.copy(fontSize = 11.sp, lineHeight = 14.sp, fontWeight = FontWeight.SemiBold)
    val avatarSmall: TextStyle = base.row.copy(fontSize = 9.5.sp, lineHeight = 12.sp, fontWeight = FontWeight.SemiBold)
    val field: TextStyle = base.row.copy(fontSize = 15.sp, lineHeight = 22.sp)
    val log: TextStyle = base.code.copy(fontSize = 12.sp, lineHeight = 19.sp)
}
