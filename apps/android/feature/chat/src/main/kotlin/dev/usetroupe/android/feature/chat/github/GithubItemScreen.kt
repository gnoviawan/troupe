package dev.usetroupe.android.feature.chat.github

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.files.GitSectionLabel
import dev.usetroupe.android.feature.chat.files.GitText
import dev.usetroupe.android.feature.chat.files.cardSegment
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.work.BackTopBar
import dev.usetroupe.android.feature.chat.work.pressFill
import kotlinx.coroutines.delay

/**
 * A pull request (`g-pr`) or an issue (`g-issue`). A PR reads top to bottom like a decision: the
 * state pill, the title and refs, Changes, Status, the merge button and auto-merge, then the
 * conversation, with Comment floating at the bottom. An issue ends in a dock: Hand to an agent,
 * then Comment and Close or Reopen. Sheets draw last so system back closes them first.
 */
@Composable
fun GithubItemScreen(state: GithubItemUiState, onEvent: (GithubItemEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    // The ⋯ menu is a transient view choice with no effect outside this screen.
    var menuOpen by remember { mutableStateOf(false) }
    val readOnly = state.readOnlyReason != null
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
            BackTopBar(
                title = state.title,
                subtitle = state.repo,
                onBack = { onEvent(GithubItemEvent.Back) },
                trailing = {
                    if (state.kind == GithubItemKind.Pr) {
                        TroupeIconButton(
                            icon = TroupeIcons.Bot,
                            contentDescription = "Hand to an agent",
                            onClick = { onEvent(GithubItemEvent.HandOffSheet(true)) },
                            size = 48.dp,
                            iconSize = 20.dp,
                            tint = colors.secondaryForeground,
                        )
                    }
                    TroupeIconButton(
                        icon = TroupeIcons.MoreHorizontal,
                        contentDescription = "More actions",
                        onClick = { menuOpen = true },
                        size = 48.dp,
                        iconSize = 20.dp,
                        tint = colors.secondaryForeground,
                    )
                },
            )
            state.readOnlyReason?.let { LockLine(it) }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (body) {
                    GithubItemBody.Loading -> GithubLoading(if (state.kind == GithubItemKind.Pr) "Loading pull request" else "Loading issue")
                    is GithubItemBody.Failed -> GithubFailed(body.message, onRetry = { onEvent(GithubItemEvent.Refresh) })
                    is GithubItemBody.Pr -> PrBody(pr = body.pr, readOnly = readOnly, onEvent = onEvent)
                    is GithubItemBody.Issue -> IssueBody(issue = body.issue)
                }
            }
            state.toast?.let { ResultToast(toast = it, onEvent = onEvent) }
            if (body is GithubItemBody.Issue) IssueDock(issue = body.issue, readOnly = readOnly, onEvent = onEvent)
        }
        if (menuOpen) {
            ItemMenuSheet(state = state, readOnly = readOnly, onDismiss = { menuOpen = false }, onEvent = onEvent)
        }
        state.handOffs?.let { HandOffSheet(handOffs = it, onEvent = onEvent) }
        state.mergeSheet?.let { MergeSheet(sheet = it, readOnly = readOnly, onEvent = onEvent) }
        state.composer?.let { ComposerSheet(composer = it, readOnly = readOnly, onEvent = onEvent) }
    }
}

/** The read-only reason: a lock and the words, muted. */
@Composable
private fun LockLine(text: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Lock, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        Text(text = text, style = GitText.meta, color = colors.mutedForeground, modifier = Modifier.weight(1f))
    }
}

@Composable
private fun BoxScope.PrBody(pr: GithubPrUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    val canComment = !readOnly && (pr.header.pill.glyph == GithubGlyph.PrOpen || pr.header.pill.glyph == GithubGlyph.PrDraft)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = if (canComment) 96.dp else 16.dp)) {
        item(key = "header") { ItemHeader(header = pr.header, refs = pr.headRef to pr.baseRef) }
        pr.changes?.let { changes ->
            item(key = "changes-label") { GitSectionLabel("Changes") }
            item(key = "changes") { CardRows { ChangesRow(changes) } }
        }
        pr.checks?.let { checks ->
            item(key = "status-label") { GitSectionLabel("Status") }
            item(key = "checks") { CardRows { ChecksRow(checks, onClick = { onEvent(GithubItemEvent.OpenChecks) }) } }
        }
        pr.mergeReason?.let { reason ->
            item(key = "why") {
                Text(
                    text = reason,
                    style = GitText.meta,
                    color = TroupeTheme.colors.mutedForeground,
                    modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 8.dp),
                )
            }
        }
        pr.merge?.let { merge ->
            item(key = "merge") { MergeRow(merge = merge, readOnly = readOnly, onEvent = onEvent) }
            item(key = "auto-merge") { AutoMergeRow(merge = merge, readOnly = readOnly, onEvent = onEvent) }
        }
        item(key = "conversation") { GitSectionLabel("Conversation") }
        conversation(body = pr.body, comments = pr.comments)
    }
    if (canComment) {
        Box(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(96.dp)
                .background(Brush.verticalGradient(0f to Color.Transparent, 0.7f to TroupeTheme.colors.background)),
        )
        CommentFab(
            onClick = { onEvent(GithubItemEvent.Composer(true)) },
            modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 16.dp),
        )
    }
}

@Composable
private fun IssueBody(issue: GithubIssueUi) {
    val colors = TroupeTheme.colors
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item(key = "header") { ItemHeader(header = issue.header, refs = null) }
        if (issue.body.isNotBlank()) {
            item(key = "body") {
                AgentProse(
                    markdown = issue.body,
                    streaming = false,
                    filePathLinks = false,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp),
                )
            }
        }
        item(key = "comments-label") {
            GitSectionLabel("Comments") {
                Text(text = issue.comments.size.toString(), style = GitText.count, color = colors.mutedForeground, maxLines = 1)
            }
        }
        if (issue.comments.isEmpty()) {
            item(key = "no-comments") {
                Text(
                    text = "No comments yet.",
                    style = GitText.meta,
                    color = colors.mutedForeground,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp),
                )
            }
        }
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
                modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, bottom = 10.dp),
            )
        }
    }
    items(comments, key = { "c:${it.id}" }) { CommentRow(it) }
}

/** `.g-hd`: the solid pill and byline, the title, the refs, then labels and assignees. */
@Composable
private fun ItemHeader(header: GithubHeaderUi, refs: Pair<String, String>?) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 12.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            StatePill(header.pill)
            Text(
                text = header.byline,
                style = GitText.meta,
                color = colors.mutedForeground,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
        Text(
            text = header.title,
            style = GithubItemText.title,
            color = colors.foreground,
            modifier = Modifier.padding(top = 10.dp, bottom = 8.dp).semantics { heading() },
        )
        if (refs != null) RefsRow(head = refs.first, base = refs.second)
        if (header.labels.isNotEmpty() || header.assignees.isNotEmpty()) {
            LabelsAndAssignees(labels = header.labels, assignees = header.assignees)
        } else {
            Spacer(Modifier.height(8.dp))
        }
    }
}

/** The one solid status pill, as on github.com (docs/design/status.md "GitHub items"). */
@Composable
private fun StatePill(pill: GithubPillUi) {
    val colors = TroupeTheme.colors
    val look = pill.glyph.look(colors)
    Row(
        Modifier
            .heightIn(min = 28.dp)
            .background(look.fill, RoundedCornerShape(14.dp))
            .padding(start = 10.dp, end = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(look.icon, contentDescription = null, tint = look.onFill, modifier = Modifier.size(15.dp))
        Text(text = pill.label, style = GithubItemText.pill, color = look.onFill, maxLines = 1)
    }
}

/** `.g-br`: `fix-login → main` in mono refs. */
@Composable
private fun RefsRow(head: String, base: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.semantics(mergeDescendants = true) { contentDescription = "Merges $head into $base" },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Ref(head, Modifier.weight(1f, fill = false))
        Icon(TroupeIcons.ArrowRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        Ref(base, Modifier.weight(1f, fill = false))
    }
}

@Composable
private fun Ref(name: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Box(
        modifier
            .heightIn(min = 24.dp)
            .background(colors.muted, RoundedCornerShape(7.dp))
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(text = name, style = GithubItemText.ref, color = colors.secondaryForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** `.g-meta`: the tag glyph and label badges, then the people glyph and assignee initials. No chevron: nothing edits them here. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LabelsAndAssignees(labels: List<String>, assignees: List<String>) {
    val colors = TroupeTheme.colors
    val words = buildList {
        if (labels.isNotEmpty()) add("Labels: ${labels.joinToString(", ")}")
        if (assignees.isNotEmpty()) add("Assignees: ${assignees.joinToString(", ")}")
    }.joinToString(". ")
    FlowRow(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .padding(vertical = 11.dp)
            .clearAndSetSemantics { contentDescription = words },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (labels.isNotEmpty()) {
            MetaGlyph(TroupeIcons.Tag)
            labels.forEach { LabelBadge(it) }
        }
        if (assignees.isNotEmpty()) {
            if (labels.isNotEmpty()) Spacer(Modifier.width(2.dp))
            MetaGlyph(TroupeIcons.User)
            assignees.forEach { Initials(it, size = 22.dp) }
        }
    }
    Spacer(Modifier.height(4.dp))
}

@Composable
private fun MetaGlyph(icon: ImageVector) {
    Box(Modifier.height(22.dp), contentAlignment = Alignment.Center) {
        Icon(icon, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(15.dp))
    }
}

/** `.g-lbl`: a neutral label badge. */
@Composable
private fun LabelBadge(text: String) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(7.dp)
    Box(
        Modifier
            .heightIn(min = 22.dp)
            .background(colors.secondary, shape)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text = text, style = GitText.pill, color = colors.secondaryForeground, maxLines = 1)
    }
}

/** Initials in a circle: 22dp for assignees, 28dp beside a comment. */
@Composable
private fun Initials(text: String, size: Dp) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(size)
            .background(colors.secondary, TroupeRadii.Full)
            .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            style = if (size > 24.dp) GithubItemText.avatar else GithubItemText.avatarSmall,
            color = colors.secondaryForeground,
            maxLines = 1,
        )
    }
}

/** One `.list` card holding [content]'s rows. */
@Composable
private fun CardRows(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .cardSegment(),
        content = content,
    )
}

/** `4 files changed  +13 −1`: no chevron, since no route lists a PR's files. */
@Composable
private fun ChangesRow(changes: GithubChangesUi) {
    val colors = TroupeTheme.colors
    val files = if (changes.files == 1L) "1 file changed" else "${changes.files} files changed"
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .semantics(mergeDescendants = true) {
                contentDescription = "$files, ${changes.added} lines added, ${changes.removed} lines removed"
            }
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.FileDiff, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
        Text(text = files, style = GithubItemText.row, color = colors.foreground, modifier = Modifier.weight(1f))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(text = "+${changes.added}", style = GithubItemText.value, color = colors.diffAddedForeground, maxLines = 1)
            Text(text = "−${changes.removed}", style = GithubItemText.value, color = colors.destructive, maxLines = 1)
        }
    }
}

/** The Status card's Checks row: the tone, `3 passed, 1 running` and a chevron to the checks screen. */
@Composable
private fun ChecksRow(checks: GithubChecksRowUi, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "Checks, ${checks.summary}. Opens the checks" }
            .heightIn(min = 48.dp)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) { CheckToneIcon(checks.tone, size = 18.dp) }
        Text(text = "Checks", style = GithubItemText.row, color = colors.foreground, modifier = Modifier.weight(1f))
        Text(
            text = checks.summary,
            style = GithubItemText.value,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
    }
}

/** `.g-mg`: the big merge button and the cog that opens the merge sheet. */
@Composable
private fun MergeRow(merge: GithubMergeUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, top = 12.dp),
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

/** `.g-auto`: Auto-merge when checks pass, as a switch. */
@Composable
private fun AutoMergeRow(merge: GithubMergeUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val enabled = merge.autoMergeEnabled && !readOnly
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(
                value = merge.autoMerge,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = { onEvent(GithubItemEvent.AutoMerge(it)) },
            )
            .semantics { stateDescription = if (merge.autoMerge) "On" else "Off" }
            .heightIn(min = 52.dp)
            .padding(horizontal = 20.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Clock, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
        Text(
            text = "Auto-merge when checks pass",
            style = GithubItemText.row,
            color = if (enabled) colors.foreground else colors.disabledForeground,
            modifier = Modifier.weight(1f),
        )
        GithubSwitch(checked = merge.autoMerge, enabled = enabled)
    }
}

/** The settings switch's shape: a 51x31 track, `switch-track-on` blue when on. */
@Composable
private fun GithubSwitch(checked: Boolean, enabled: Boolean) {
    val colors = TroupeTheme.colors
    val x by animateDpAsState(
        if (checked) 26.dp else 4.dp,
        tween(if (TroupeTheme.reducedMotion) 0 else TroupeDurations.FAST, easing = TroupeEasing.Out),
        label = "switch-thumb",
    )
    val track = when {
        !enabled && checked -> colors.switchTrackOnDisabled
        !enabled -> colors.switchTrackOffDisabled
        checked -> colors.switchTrackOn
        else -> colors.switchTrackOff
    }
    val thumb = when {
        !enabled && checked -> colors.switchThumbOnDisabled
        !enabled -> colors.switchThumbOffDisabled
        checked -> colors.switchThumbOn
        else -> colors.switchThumbOff
    }
    Box(Modifier.size(51.dp, 31.dp).background(track, TroupeRadii.Full)) {
        Box(
            Modifier
                .offset(x = x, y = 4.dp)
                .size(23.dp)
                .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.Full, fill = thumb),
        )
    }
}

/** `.g-cmt`: initials, `author · age`, and the comment drawn with the chat's markdown. */
@Composable
private fun CommentRow(comment: GithubCommentUi) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 10.dp),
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

/** `.g-fab`: Comment floating bottom right on the popover surface. Not blue: merge is the screen's primary. */
@Composable
private fun CommentFab(onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(24.dp)
    val interaction = remember { MutableInteractionSource() }
    Row(
        modifier
            .troupeShadow(TroupeTheme.shadows.lg, shape, fill = colors.popover)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .background(pressFill(interaction), shape)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(start = 16.dp, end = 18.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.MessageSquare, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(18.dp))
        Text(text = "Comment", style = TroupeTheme.typography.button, color = colors.foreground, maxLines = 1)
    }
}

/** `.g-dock`: Hand to an agent, then Comment and Close or Reopen side by side. */
@Composable
private fun IssueDock(issue: GithubIssueUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    val reopen = issue.header.pill.glyph != GithubGlyph.IssueOpen
    GithubDock {
        TroupeButton(
            text = "Hand to an agent",
            onClick = { onEvent(GithubItemEvent.HandOffSheet(true)) },
            leadingIcon = TroupeIcons.Bot,
            modifier = Modifier.fillMaxWidth(),
        )
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TroupeButton(
                text = "Comment",
                onClick = { onEvent(GithubItemEvent.Composer(true)) },
                variant = TroupeButtonVariant.Secondary,
                enabled = !readOnly,
                leadingIcon = TroupeIcons.MessageSquare,
                modifier = Modifier.weight(1f),
            )
            BusyButton(
                label = issue.stateAction,
                icon = if (reopen) TroupeIcons.RotateCcw else TroupeIcons.CircleCheck,
                busy = issue.stateBusy,
                enabled = !readOnly && !issue.stateBusy,
                variant = TroupeButtonVariant.Secondary,
                onClick = { onEvent(GithubItemEvent.ToggleState) },
                modifier = Modifier.weight(1f),
            )
        }
    }
}

/** The bottom dock over a top hairline, on the page background. */
@Composable
internal fun GithubDock(content: @Composable ColumnScope.() -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .background(colors.background)
            .hairlineTop(colors.border, TroupeHairline.Thin)
            .padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 12.dp),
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
    TroupeButton(onClick = onClick, modifier = modifier, variant = variant, enabled = enabled) {
        if (busy) {
            TroupeSpinner(size = 16.dp, tint = LocalContentColor.current)
        } else {
            Icon(icon, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(16.dp))
        }
        Text(text = label, style = LocalTextStyle.current, color = LocalContentColor.current, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A result line after a write, with Undo for a close. It leaves on its own after a few seconds. */
@Composable
private fun ResultToast(toast: GithubToastUi, onEvent: (GithubItemEvent) -> Unit) {
    val colors = TroupeTheme.colors
    LaunchedEffect(toast) {
        delay(TOAST_MS)
        onEvent(GithubItemEvent.DismissToast)
    }
    Row(
        Modifier
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .fillMaxWidth()
            .testTag("github-toast")
            .background(colors.card, TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }
            .padding(start = 16.dp, top = 2.dp, bottom = 2.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = toast.text,
            style = TroupeTheme.typography.row,
            color = colors.foreground,
            modifier = Modifier.weight(1f).padding(vertical = 12.dp),
        )
        if (toast.undo) {
            TroupeButton(text = "Undo", onClick = { onEvent(GithubItemEvent.Undo) }, variant = TroupeButtonVariant.Ghost, size = TroupeButtonSize.Sm)
        }
        TroupeIconButton(
            icon = TroupeIcons.X,
            contentDescription = "Dismiss",
            onClick = { onEvent(GithubItemEvent.DismissToast) },
            iconSize = 14.dp,
            tint = colors.mutedForeground,
        )
    }
}

/** The PWA's `Toaster` duration. */
private const val TOAST_MS = 4_000L

/** ⋯: Open on GitHub, Copy link, and for an open issue Close as not planned. */
@Composable
private fun ItemMenuSheet(state: GithubItemUiState, readOnly: Boolean, onDismiss: () -> Unit, onEvent: (GithubItemEvent) -> Unit) {
    val openIssue = (state.body as? GithubItemBody.Issue)?.issue?.header?.pill?.glyph == GithubGlyph.IssueOpen
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = state.title, bodySpacing = 10.dp) {
        SheetGroup {
            SheetRow(
                title = "Open on GitHub",
                icon = TroupeIcons.ExternalLink,
                onClick = {
                    onDismiss()
                    onEvent(GithubItemEvent.OpenOnGithub)
                },
            )
            SheetRow(
                title = "Copy link",
                icon = TroupeIcons.Link2,
                onClick = {
                    onDismiss()
                    onEvent(GithubItemEvent.CopyLink)
                },
            )
        }
        if (openIssue) {
            SheetGroup {
                SheetRow(
                    title = "Close as not planned",
                    icon = TroupeIcons.CircleMinus,
                    enabled = !readOnly,
                    onClick = {
                        onDismiss()
                        onEvent(GithubItemEvent.CloseNotPlanned)
                    },
                )
            }
        }
    }
}

/** The bot icon's sheet: each hand-off with what it does, in words, since hints never show on touch. */
@Composable
private fun HandOffSheet(handOffs: List<GithubHandOff>, onEvent: (GithubItemEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.HandOffSheet(false)) },
        title = "Hand to an agent",
        bodySpacing = 10.dp,
    ) {
        SheetGroup {
            handOffs.forEach { handOff ->
                key(handOff) {
                    SheetRow(
                        title = handOff.title,
                        subtitle = handOff.hint,
                        icon = TroupeIcons.Bot,
                        onClick = { onEvent(GithubItemEvent.HandOff(handOff)) },
                    )
                }
            }
        }
    }
}

/** The cog's sheet (`g-merge`): the method rows, the picked one on the keycap, and the button that repeats it. */
@Composable
private fun MergeSheet(sheet: GithubMergeSheetUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.MergeSheet(false)) },
        title = sheet.title,
        bodySpacing = 2.dp,
    ) {
        Column(Modifier.fillMaxWidth().selectableGroup(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            sheet.options.forEach { option ->
                key(option.method) {
                    MethodRow(option = option, enabled = !sheet.busy, onClick = { onEvent(GithubItemEvent.PickMethod(option.method)) })
                }
            }
        }
        BusyButton(
            label = sheet.button,
            icon = TroupeIcons.GitMerge,
            busy = sheet.busy,
            enabled = sheet.enabled && !sheet.busy && !readOnly,
            variant = TroupeButtonVariant.Primary,
            onClick = { onEvent(GithubItemEvent.Merge) },
            modifier = Modifier.fillMaxWidth().padding(top = 14.dp),
        )
    }
}

/** `.g-mo`: the method and what it does to the branch. Picked wears the keycap, never a tick. */
@Composable
private fun MethodRow(option: GithubMergeOptionUi, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(13.dp)
    val interaction = remember { MutableInteractionSource() }
    Column(
        Modifier
            .fillMaxWidth()
            .then(
                if (option.selected) {
                    Modifier.keycap(shape).border(TroupeHairline.Thin, colors.popoverEdge, shape)
                } else {
                    Modifier.background(pressFill(interaction), shape)
                },
            )
            .selectable(
                selected = option.selected,
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.RadioButton,
                onClick = onClick,
            )
            .heightIn(min = 58.dp)
            .padding(horizontal = 14.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(text = option.title, style = GitText.rowTitle, color = colors.foreground)
        Text(text = option.detail, style = GitText.meta, color = colors.mutedForeground)
    }
}

/** The comment composer: a multi-line field, the error in words, and Send. */
@Composable
private fun ComposerSheet(composer: GithubComposerUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(12.dp)
    val style = GithubItemText.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.Composer(false)) },
        title = "Comment",
        modifier = Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)),
        bodySpacing = 10.dp,
    ) {
        BasicTextField(
            value = composer.draft,
            onValueChange = { onEvent(GithubItemEvent.Draft(it)) },
            enabled = !composer.sending && !readOnly,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            minLines = 3,
            maxLines = 10,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(focus)
                .semantics { contentDescription = "Comment" },
            decorationBox = { inner ->
                Box(
                    Modifier
                        .fillMaxWidth()
                        .background(colors.controlFill, shape)
                        .border(TroupeHairline.Regular, colors.popoverEdge, shape)
                        .padding(horizontal = 14.dp, vertical = 11.dp),
                ) {
                    if (composer.draft.isEmpty()) {
                        Text(text = "Leave a comment", style = style, color = colors.mutedForeground)
                    }
                    inner()
                }
            },
        )
        LaunchedEffect(Unit) { focus.requestFocus() }
        composer.error?.let { error ->
            Text(
                text = error,
                style = GitText.meta,
                color = colors.destructive,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp).semantics { liveRegion = LiveRegionMode.Assertive },
            )
        }
        BusyButton(
            label = if (composer.sending) "Sending…" else "Send",
            icon = TroupeIcons.ArrowUp,
            busy = composer.sending,
            enabled = composer.draft.isNotBlank() && !composer.sending && !readOnly,
            variant = TroupeButtonVariant.Primary,
            onClick = { onEvent(GithubItemEvent.SendComment) },
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

/** A check's result as a glyph: passed a success check, failed a destructive cross, running a muted spinner. */
@Composable
internal fun CheckToneIcon(tone: CheckTone?, size: Dp) {
    val colors = TroupeTheme.colors
    when (tone) {
        CheckTone.Passed -> Icon(TroupeIcons.CircleCheck, contentDescription = null, tint = colors.success, modifier = Modifier.size(size))
        CheckTone.Failed -> Icon(TroupeIcons.XCircle, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(size))
        CheckTone.Running -> TroupeSpinner(size = size * 0.8f, tint = colors.mutedForeground)
        CheckTone.Skipped -> Icon(TroupeIcons.CircleMinus, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(size))
        null -> Icon(TroupeIcons.Circle, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(size))
    }
}

/** A muted spinner in the middle of the free space, labelled for TalkBack. */
@Composable
internal fun GithubLoading(label: String) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        TroupeSpinner(size = 20.dp, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.semantics { contentDescription = label })
    }
}

/** What went wrong, in words, and Retry. */
@Composable
internal fun GithubFailed(message: String, onRetry: () -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxSize()
            .padding(horizontal = 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
            Text(text = "Failed", style = GitText.rowTitle, color = colors.destructive, maxLines = 1)
        }
        Text(
            text = message,
            style = TroupeTheme.typography.body,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
        TroupeButton(text = "Retry", onClick = onRetry, variant = TroupeButtonVariant.Secondary, leadingIcon = TroupeIcons.RefreshCw)
    }
}

/** An item state's glyph, ink and solid pill colours (docs/design/status.md "GitHub items"). */
private data class GlyphLook(val icon: ImageVector, val fill: Color, val onFill: Color)

private fun GithubGlyph.look(colors: TroupeColors): GlyphLook = when (this) {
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
