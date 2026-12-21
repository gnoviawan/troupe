package dev.usetroupe.android.feature.projects.files

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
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
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.feature.projects.shell.CenteredNote
import dev.usetroupe.android.feature.projects.shell.MORE_ACTIONS_LABEL
import dev.usetroupe.android.feature.projects.shell.MetaDot
import dev.usetroupe.android.feature.projects.shell.ShellCardShape
import dev.usetroupe.android.feature.projects.shell.ShellHairline
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.pressedRowFill
import dev.usetroupe.android.feature.projects.shell.shellCard

/**
 * The Files segment (mockup `f-files`): breadcrumbs, the search target, then one folder as a card
 * of rows, folders first. A tap opens a row, a long press (or TalkBack's custom action) its
 * actions. Rename and new entries edit in place; system back cancels them.
 */
@Composable
internal fun FilesTree(tree: TreeUiState, readOnly: Boolean, onEvent: (FilesEvent) -> Unit) {
    Column(Modifier.fillMaxSize()) {
        if (tree.crumbs.isNotEmpty()) Crumbs(tree.crumbs, onGoTo = { onEvent(FilesEvent.GoTo(it)) })
        if (tree.phase != LoadPhase.NoProject) SearchTarget(onClick = { onEvent(FilesEvent.Search) })
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (val phase = tree.phase) {
                LoadPhase.Loading -> FilesLoading()
                LoadPhase.NoProject -> CenteredNote("Pick a project to see its files")
                is LoadPhase.Failed -> FilesFailed(phase.message, onRetry = { onEvent(FilesEvent.Refresh) })
                LoadPhase.Ready ->
                    if (tree.rows.isEmpty() && tree.creating == null) {
                        CenteredNote("This folder is empty")
                    } else {
                        FileList(tree = tree, readOnly = readOnly, onEvent = onEvent)
                    }
            }
        }
    }
}

/**
 * `.f-crumb`: the project root down to this folder. Every part but the last goes there. A deep path
 * scrolls, starting at its end, so the current folder stays in view.
 */
@Composable
private fun Crumbs(crumbs: List<Crumb>, onGoTo: (String) -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(8.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 14.dp, end = 12.dp)
            .horizontalScroll(rememberScrollState(), reverseScrolling = true),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        crumbs.forEachIndexed { index, crumb ->
            key(crumb.path) {
                if (index > 0) {
                    Icon(
                        TroupeIcons.ChevronRight,
                        contentDescription = null,
                        tint = colors.mutedForeground.copy(alpha = 0.6f),
                        modifier = Modifier.size(14.dp),
                    )
                }
                val current = index == crumbs.lastIndex
                val interaction = remember { MutableInteractionSource() }
                val pressedFill = pressedRowFill(interaction)
                Box(
                    Modifier
                        .heightIn(min = TroupeTouch.Target)
                        .then(
                            if (current) {
                                Modifier.semantics { heading() }
                            } else {
                                Modifier.clickable(
                                    interactionSource = interaction,
                                    indication = null,
                                    onClickLabel = "Go to ${crumb.label}",
                                    role = Role.Button,
                                    onClick = { onGoTo(crumb.path) },
                                )
                            },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = crumb.label,
                        style = if (current) ShellText.chipOn else ShellText.chip,
                        color = if (current) colors.foreground else colors.mutedForeground,
                        maxLines = 1,
                        modifier = Modifier
                            .background(if (current) Color.Transparent else pressedFill, shape)
                            .padding(horizontal = 6.dp, vertical = 4.dp),
                    )
                }
            }
        }
    }
}

/** `.f-field`: looks like a field, opens search. */
@Composable
private fun SearchTarget(onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(22.dp)
    Box(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            .heightIn(min = TroupeTouch.Target)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Search files and text" },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 44.dp)
                .background(colors.secondary, shape)
                .border(TroupeHairline.Thin, colors.popoverEdge, shape)
                .padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
            Text(
                text = "Search files and text",
                style = TroupeTheme.typography.row,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun FileList(tree: TreeUiState, readOnly: Boolean, onEvent: (FilesEvent) -> Unit) {
    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(bottom = 12.dp),
    ) {
        Column(
            Modifier
                .padding(horizontal = 12.dp)
                .fillMaxWidth()
                .shellCard()
                .clip(ShellCardShape),
        ) {
            val creating = tree.creating
            if (creating != null && !readOnly) {
                NewEntryRow(
                    kind = creating,
                    onCreate = { onEvent(FilesEvent.Create(creating, it)) },
                    onCancel = { onEvent(FilesEvent.StartCreate(null)) },
                )
                if (tree.rows.isNotEmpty()) ShellHairline(start = 58.dp)
            }
            tree.rows.forEachIndexed { index, row ->
                key(row.path) {
                    if (index > 0) ShellHairline(start = 58.dp)
                    if (tree.renaming == row.path && !readOnly) {
                        RenameRow(
                            row = row,
                            onRename = { onEvent(FilesEvent.Rename(row, it)) },
                            onCancel = { onEvent(FilesEvent.CancelRename) },
                        )
                    } else {
                        FileRow(
                            row = row,
                            onClick = { onEvent(FilesEvent.Open(row)) },
                            onLongClick = { onEvent(FilesEvent.Actions(row)) },
                        )
                    }
                }
            }
        }
    }
}

/**
 * `.list .row`: the glyph, the name, and a second line that is the git word in the diff colours
 * with its counts, or the size and age. Folders end in a chevron; ignored entries are dimmed.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FileRow(row: FileRowUi, onClick: () -> Unit, onLongClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val label = fileRowLabel(row)
    Row(
        Modifier
            .fillMaxWidth()
            .background(pressedRowFill(interaction))
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onLongClickLabel = MORE_ACTIONS_LABEL,
                onLongClick = onLongClick,
                onClick = onClick,
            )
            .semantics {
                contentDescription = label
                customActions = listOf(
                    CustomAccessibilityAction(MORE_ACTIONS_LABEL) {
                        onLongClick()
                        true
                    },
                )
            }
            .heightIn(min = 60.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .alpha(if (row.ignored) 0.5f else 1f),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FileGlyph(
            icon = fileIcon(row.name, row.isDirectory),
            tint = if (row.isDirectory) colors.secondaryForeground else colors.mutedForeground,
        )
        Column(Modifier.weight(1f)) {
            Text(
                text = row.name,
                style = ShellText.rowTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            FileMetaLine(row)
        }
        if (row.isDirectory) {
            Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        }
    }
}

@Composable
private fun FileMetaLine(row: FileRowUi) {
    val colors = TroupeTheme.colors
    val git = row.git
    val segments = if (git == null && row.meta.isNotEmpty()) row.meta.split(" · ") else emptyList()
    if (git == null && segments.isEmpty()) return
    Row(
        Modifier.padding(top = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (git != null) {
            Text(text = git.word.label, style = ShellText.meta, color = git.word.ink(colors), maxLines = 1)
            DiffCounts(git.added, git.removed)
        }
        segments.forEachIndexed { index, segment ->
            if (index > 0) MetaDot()
            Text(
                text = segment,
                style = ShellText.meta,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
    }
}

private fun fileRowLabel(row: FileRowUi): String {
    val parts = mutableListOf(row.name, if (row.isDirectory) "folder" else "file")
    val git = row.git
    if (git != null) {
        parts += git.word.label
        diffWords(git.added, git.removed).takeIf { it.isNotEmpty() }?.let { parts += it }
    } else if (row.meta.isNotEmpty()) {
        parts += row.meta.replace(" · ", ", ")
    }
    if (row.ignored) parts += "ignored by Git"
    return parts.joinToString(", ")
}

@Composable
private fun RenameRow(row: FileRowUi, onRename: (String) -> Unit, onCancel: () -> Unit) {
    BackHandler(onBack = onCancel)
    // A file's name is selected up to its extension, so typing keeps the extension.
    val stemEnd = if (row.isDirectory) row.name.length else row.name.lastIndexOf('.').takeIf { it > 0 } ?: row.name.length
    InlineNameRow(
        icon = fileIcon(row.name, row.isDirectory),
        initial = TextFieldValue(row.name, TextRange(0, stemEnd)),
        placeholder = row.name,
        label = "New name for ${row.name}",
        onDone = { name ->
            val trimmed = name.trim()
            if (trimmed.isEmpty() || trimmed == row.name) onCancel() else onRename(trimmed)
        },
    )
}

@Composable
private fun NewEntryRow(kind: NewEntry, onCreate: (String) -> Unit, onCancel: () -> Unit) {
    BackHandler(onBack = onCancel)
    val folder = kind == NewEntry.Folder
    InlineNameRow(
        icon = if (folder) TroupeIcons.Folder else TroupeIcons.File,
        initial = TextFieldValue(""),
        placeholder = if (folder) "new-folder" else "new-file.txt",
        label = if (folder) "New folder name" else "New file name",
        onDone = { name ->
            val trimmed = name.trim()
            if (trimmed.isEmpty()) onCancel() else onCreate(trimmed)
        },
    )
}

/**
 * A row whose name is a field: focused on entry, Done commits. The field owns its text while it is
 * shown, since the draft lives nowhere else.
 */
@Composable
private fun InlineNameRow(
    icon: ImageVector,
    initial: TextFieldValue,
    placeholder: String,
    label: String,
    onDone: (String) -> Unit,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    var field by remember { mutableStateOf(initial) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 60.dp)
            .padding(start = 14.dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FileGlyph(icon = icon, tint = colors.mutedForeground)
        Box(
            Modifier
                .weight(1f)
                .heightIn(min = 44.dp)
                .background(colors.background, TroupeRadii.LgShape)
                .border(TroupeHairline.Regular, colors.input, TroupeRadii.LgShape)
                .padding(horizontal = 12.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            BasicTextField(
                value = field,
                onValueChange = { field = it },
                singleLine = true,
                textStyle = style,
                cursorBrush = SolidColor(colors.foreground),
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    imeAction = ImeAction.Done,
                ),
                keyboardActions = KeyboardActions(onDone = { onDone(field.text) }),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(focus)
                    .semantics { contentDescription = label },
                decorationBox = { inner ->
                    Box(contentAlignment = Alignment.CenterStart) {
                        if (field.text.isEmpty()) {
                            Text(text = placeholder, style = style, color = colors.mutedForeground, maxLines = 1)
                        }
                        inner()
                    }
                },
            )
        }
    }
}
