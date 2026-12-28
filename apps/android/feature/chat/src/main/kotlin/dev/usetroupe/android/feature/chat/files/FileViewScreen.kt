package dev.usetroupe.android.feature.chat.files

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.HeaderToggle
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownActions
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.chat.work.diffStatText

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
            bodyPadding = PaddingValues(0.dp),
            bodySpacing = 0.dp,
        ) {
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
        ConfirmSheet(
            visible = editor?.confirmLeave == true,
            onDismissRequest = { onEvent(FileViewEvent.CancelClose) },
            question = "Save changes to ${state.name}?",
            confirmLabel = "Save",
            onConfirm = { onEvent(FileViewEvent.SaveAndClose) },
            message = "Discard throws away what you changed since the last save.",
            other = {
                TroupeButton("Discard", { onEvent(FileViewEvent.DiscardAndClose) }, variant = TroupeButtonVariant.Destructive, size = TroupeButtonSize.Phone)
            },
        )
    }
}

@Composable
private fun ColumnScope.FileViewerPane(state: FileViewUiState, onEvent: (FileViewEvent) -> Unit, onMore: () -> Unit) {
    val body = state.body
    val markdown = body is FileBody.Text && body.markdown
    val preview = markdown && state.mode == MarkdownMode.Preview
    PageHeader(title = state.name, onBack = { onEvent(FileViewEvent.Back) }, line = state.folder.ifEmpty { null }) {
        if (body is FileBody.Text && !preview) {
            HeaderToggle(TroupeIcons.AlignLeft, "Wrap lines", state.wrap) { onEvent(FileViewEvent.ToggleWrap) }
        }
        if (body !is FileBody.Loading) HeaderAction(TroupeIcons.MoreHorizontal, "More actions", onMore)
    }
    state.git?.let { git ->
        SheetRow("See changes", Modifier.semantics { contentDescription = "See changes, ${gitSpoken(git)}" }, subtitle = gitWords(git), chevron = true) { onEvent(FileViewEvent.SeeChanges) }
    }
    if (markdown) {
        Segment(
            options = listOf(SegmentOption(MarkdownMode.Preview, "Preview"), SegmentOption(MarkdownMode.Source, "Source")),
            selected = state.mode,
            onSelect = { onEvent(FileViewEvent.Mode(it)) },
            label = "How to show it",
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 6.dp),
        )
    }
    Box(Modifier.weight(1f).fillMaxWidth()) {
        when (body) {
            FileBody.Loading -> PageLoading("Loading ${state.name}")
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
            is FileBody.Unsupported -> PageNote(body.detail, title = body.headline, action = "Try again".takeIf { body.canRetry }, live = true) { onEvent(FileViewEvent.Retry) }
        }
    }
    if (body !is FileBody.Loading) {
        ViewerActions(
            canEdit = body is FileBody.Text && state.readOnlyReason == null,
            readOnlyReason = state.readOnlyReason,
            onEvent = onEvent,
        )
    }
}

/** `Modified · +18 −4 · Staged`, in the colours of the Files tab. */
@Composable
private fun gitWords(git: FileGitStrip): AnnotatedString {
    val ink = statusInk(git.status)
    val stat = diffStatText(git.added, git.removed)
    return buildAnnotatedString {
        withStyle(SpanStyle(color = ink)) { append(git.status.label) }
        if (stat != null) {
            append(" · ")
            append(stat)
        }
        if (git.staged && git.status != ChangedFileStatus.Staged) append(" · Staged")
    }
}

/** [gitWords] for a screen reader: "Modified, 18 added, 4 removed". */
private fun gitSpoken(git: FileGitStrip): String = listOfNotNull(
    git.status.label,
    "${git.added} added, ${git.removed} removed".takeIf { git.added > 0 || git.removed > 0 },
    "Staged".takeIf { git.staged && git.status != ChangedFileStatus.Staged },
).joinToString(", ")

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

/** Edit (the one primary) and Mention in chat, and why the file cannot be changed here. */
@Composable
private fun ViewerActions(canEdit: Boolean, readOnlyReason: String?, onEvent: (FileViewEvent) -> Unit) {
    Column(Modifier.fillMaxWidth().hairlineTop(TroupeTheme.colors.border, TroupeHairline.Thin).padding(vertical = 10.dp)) {
        if (readOnlyReason != null) RowNote(readOnlyReason)
        ButtonRow(Modifier.padding(horizontal = 20.dp)) {
            TroupeButton(
                text = "Edit",
                onClick = { onEvent(FileViewEvent.Edit) },
                size = TroupeButtonSize.Phone,
                enabled = canEdit,
                leadingIcon = TroupeIcons.Edit,
            )
            TroupeButton(
                text = "Mention in chat",
                onClick = { onEvent(FileViewEvent.Mention) },
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Phone,
                leadingIcon = TroupeIcons.AtSign,
            )
        }
    }
}
