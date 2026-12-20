package dev.usetroupe.android.feature.chat.files

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownActions
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus

/**
 * One file, full screen (mockups `f-viewer`, `f-markdown`, `f-editor`, `f-conflict`). It opens
 * read-only so a scroll never pops the keyboard; Edit swaps in the editor. While viewing, system back
 * is the navigation stack's; while editing it is [FileViewEvent.CloseEditor], which asks first when
 * the draft is not saved.
 */
@Composable
fun FileViewScreen(state: FileViewUiState, onEvent: (FileViewEvent) -> Unit, modifier: Modifier = Modifier) {
    val editor = state.editor
    var moreOpen by rememberSaveable { mutableStateOf(false) }
    BackHandler(enabled = editor != null && !editor.confirmLeave) { onEvent(FileViewEvent.CloseEditor) }

    Box(modifier.fillMaxSize().background(TroupeTheme.colors.background).testTag("file-view")) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
            if (editor != null) {
                FileEditorPane(state, editor, onEvent)
            } else {
                FileViewerPane(state, onEvent, onMore = { moreOpen = true })
            }
        }
        TroupeMobileSheet(
            visible = moreOpen && editor == null,
            onDismissRequest = { moreOpen = false },
            title = state.name,
        ) {
            SheetGroup {
                SheetRow(
                    title = "Copy path",
                    subtitle = state.path,
                    icon = TroupeIcons.Copy,
                    onClick = {
                        moreOpen = false
                        onEvent(FileViewEvent.CopyPath)
                    },
                )
            }
        }
        TroupePhoneModal(
            visible = editor?.confirmLeave == true,
            onDismissRequest = { onEvent(FileViewEvent.CancelClose) },
            title = "Save changes to ${state.name}?",
            confirmLabel = "Save",
            onConfirm = { onEvent(FileViewEvent.SaveAndClose) },
            message = "Discard throws away what you changed since the last save.",
            body = {
                Spacer(Modifier.height(10.dp))
                TroupeButton(
                    text = "Discard",
                    onClick = { onEvent(FileViewEvent.DiscardAndClose) },
                    variant = TroupeButtonVariant.Secondary,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
        )
    }
}

@Composable
private fun ColumnScope.FileViewerPane(state: FileViewUiState, onEvent: (FileViewEvent) -> Unit, onMore: () -> Unit) {
    val body = state.body
    val markdown = body is FileBody.Text && body.markdown
    val preview = markdown && state.mode == MarkdownMode.Preview
    FileViewTopBar(
        title = state.name,
        subtitle = state.folder.ifEmpty { null },
        onBack = { onEvent(FileViewEvent.Back) },
    ) {
        if (body is FileBody.Text && !preview) WrapToggle(state.wrap) { onEvent(FileViewEvent.ToggleWrap) }
    }
    state.git?.let { GitStrip(it) { onEvent(FileViewEvent.SeeChanges) } }
    if (markdown) ModeSwitch(state.mode) { onEvent(FileViewEvent.Mode(it)) }
    Box(Modifier.weight(1f).fillMaxWidth()) {
        when (body) {
            FileBody.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                TroupeSpinner(size = 20.dp, modifier = Modifier.semantics { contentDescription = "Loading ${state.name}" })
            }
            is FileBody.Text -> if (preview) {
                MarkdownPreview(body.text, onEvent)
            } else {
                FileCodeView(
                    text = body.text,
                    language = body.language ?: if (markdown) "markdown" else null,
                    wrap = state.wrap,
                    focusLine = state.focusLine,
                )
            }
            is FileBody.Unsupported -> UnsupportedBody(body) { onEvent(FileViewEvent.Retry) }
        }
    }
    if (body !is FileBody.Loading) {
        ViewerActions(
            canEdit = body is FileBody.Text && state.readOnlyReason == null,
            readOnlyReason = state.readOnlyReason,
            onEvent = onEvent,
            onMore = onMore,
        )
    }
}

/**
 * A detail top bar like [dev.usetroupe.android.feature.chat.work.BackTopBar] with trailing
 * actions, and the editor's unsaved dot after the title.
 */
@Composable
internal fun FileViewTopBar(
    title: String,
    subtitle: String?,
    onBack: () -> Unit,
    dirty: Boolean = false,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(icon = TroupeIcons.ArrowLeft, contentDescription = "Back", onClick = onBack, size = 48.dp)
        Column(Modifier.weight(1f).padding(end = 4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    title,
                    style = type.sheetTitle,
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false).semantics { heading() },
                )
                if (dirty) {
                    Spacer(Modifier.width(7.dp))
                    Box(Modifier.size(7.dp).background(colors.secondaryForeground, TroupeRadii.Full))
                }
            }
            if (subtitle != null) {
                Text(
                    subtitle,
                    style = type.sheetRowSubtitle,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        actions()
    }
}

/** Wrap on shows the 10% pick fill, like any on/off control in the app bar. */
@Composable
private fun WrapToggle(on: Boolean, onToggle: () -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .padding(end = 4.dp)
            .size(48.dp)
            .clip(TroupeRadii.XlShape)
            .background(if (on) colors.foreground.copy(alpha = 0.10f) else Color.Transparent)
            .semantics { contentDescription = "Wrap lines" }
            .toggleable(value = on, role = Role.Switch, onValueChange = { onToggle() }),
        contentAlignment = Alignment.Center,
    ) {
        Icon(TroupeIcons.AlignLeft, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(18.dp))
    }
}

/** `Modified · +18 −4 … See changes ›`: the whole strip opens the diff. */
@Composable
private fun GitStrip(git: FileGitStrip, onSeeChanges: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val ink = statusInk(git.status)
    Row(
        Modifier
            .padding(start = 12.dp, end = 12.dp, bottom = 4.dp)
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .troupeShadow(TroupeTheme.shadows.xs, TroupeRadii.XlShape, fill = colors.secondary)
            .clip(TroupeRadii.XlShape)
            .clickable(onClickLabel = "See changes", role = Role.Button, onClick = onSeeChanges)
            .padding(start = 12.dp, end = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(6.dp).background(ink, TroupeRadii.Full))
        Text(git.status.label, style = type.row, color = ink, maxLines = 1)
        if (git.added > 0 || git.removed > 0) {
            Text("·", style = type.row, color = colors.mutedForeground.copy(alpha = 0.5f))
            Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(color = colors.diffAddedForeground)) { append("+${git.added}") }
                    append(" ")
                    withStyle(SpanStyle(color = colors.destructive)) { append("−${git.removed}") }
                },
                style = type.numeric,
                maxLines = 1,
                modifier = Modifier.semantics { contentDescription = "${git.added} added, ${git.removed} removed" },
            )
        }
        if (git.staged && git.status != ChangedFileStatus.Staged) {
            Text("· Staged", style = type.row, color = colors.mutedForeground, maxLines = 1)
        }
        Spacer(Modifier.weight(1f))
        Text("See changes", style = type.button, color = colors.secondaryForeground, maxLines = 1)
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
    }
}

/** Preview | Source for a Markdown file: the picked half takes the 10% fill, never a tick. */
@Composable
private fun ModeSwitch(mode: MarkdownMode, onPick: (MarkdownMode) -> Unit) {
    val colors = TroupeTheme.colors
    val segment = RoundedCornerShape(9.dp)
    Row(
        Modifier
            .padding(start = 12.dp, end = 12.dp, bottom = 8.dp)
            .fillMaxWidth()
            .background(colors.muted, TroupeRadii.XlShape)
            .padding(3.dp)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        for (option in MarkdownMode.entries) {
            val on = option == mode
            val ink = if (on) colors.foreground else colors.mutedForeground
            Row(
                Modifier
                    .weight(1f)
                    .heightIn(min = 42.dp)
                    .clip(segment)
                    .background(if (on) colors.foreground.copy(alpha = 0.10f) else Color.Transparent)
                    .selectable(selected = on, role = Role.Tab, onClick = { if (!on) onPick(option) }),
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    if (option == MarkdownMode.Preview) TroupeIcons.Eye else TroupeIcons.Code2,
                    contentDescription = null,
                    tint = ink,
                    modifier = Modifier.size(16.dp),
                )
                Text(if (option == MarkdownMode.Preview) "Preview" else "Source", style = TroupeTheme.typography.button, color = ink, maxLines = 1)
            }
        }
    }
}

/** The chat's reply renderer, so a README reads the same here as in a chat. */
@Composable
private fun MarkdownPreview(markdown: String, onEvent: (FileViewEvent) -> Unit) {
    val context = LocalContext.current
    val actions = remember(onEvent, context) {
        MarkdownActions(
            onCopy = { copyText(context, it) },
            onExternalLink = { onEvent(FileViewEvent.OpenUrl(it)) },
            onFilePath = { path, line -> onEvent(FileViewEvent.OpenLink(path, line)) },
        )
    }
    CompositionLocalProvider(LocalMarkdownActions provides actions) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 16.dp)
                .testTag("file-markdown"),
        ) {
            AgentProse(markdown = markdown, streaming = false, filePathLinks = true)
        }
    }
}

private fun copyText(context: Context, text: String) {
    val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return
    clipboard.setPrimaryClip(ClipData.newPlainText("Troupe", text))
}

@Composable
private fun UnsupportedBody(body: FileBody.Unsupported, onRetry: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        Modifier.fillMaxSize().padding(horizontal = 32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(TroupeIcons.FileQuestion, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(32.dp))
        Spacer(Modifier.height(12.dp))
        Text(
            body.headline,
            style = type.sheetTitle,
            color = colors.foreground,
            textAlign = TextAlign.Center,
            modifier = Modifier.semantics { heading() },
        )
        if (body.detail != null) {
            Spacer(Modifier.height(4.dp))
            Text(body.detail, style = type.body, color = colors.mutedForeground, textAlign = TextAlign.Center)
        }
        Spacer(Modifier.height(16.dp))
        TroupeButton(text = "Retry", onClick = onRetry, variant = TroupeButtonVariant.Secondary, leadingIcon = TroupeIcons.RefreshCw)
    }
}

/** Edit (the one primary), Mention in chat, then ⋯ for the rest. */
@Composable
private fun ViewerActions(canEdit: Boolean, readOnlyReason: String?, onEvent: (FileViewEvent) -> Unit, onMore: () -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border, TroupeHairline.Thin)
            .background(colors.background)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        if (readOnlyReason != null) {
            Text(
                readOnlyReason,
                style = TroupeTheme.typography.caption,
                color = colors.mutedForeground,
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            TroupeButton(
                text = "Edit",
                onClick = { onEvent(FileViewEvent.Edit) },
                variant = TroupeButtonVariant.Primary,
                enabled = canEdit,
                leadingIcon = TroupeIcons.Edit,
                modifier = Modifier.weight(1f),
            )
            TroupeButton(
                onClick = { onEvent(FileViewEvent.Mention) },
                variant = TroupeButtonVariant.Secondary,
                modifier = Modifier.weight(1.25f),
            ) {
                Icon(TroupeIcons.AtSign, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(16.dp))
                Text(
                    "Mention in chat",
                    style = TroupeTheme.typography.button,
                    color = LocalContentColor.current,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            TroupeButton(onClick = onMore, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Icon) {
                Icon(TroupeIcons.MoreHorizontal, contentDescription = "More actions", tint = LocalContentColor.current, modifier = Modifier.size(18.dp))
            }
        }
    }
}
