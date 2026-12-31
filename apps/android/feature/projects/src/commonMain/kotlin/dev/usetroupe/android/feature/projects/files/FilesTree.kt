package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.feature.projects.shell.MORE_ACTIONS_LABEL

/**
 * All files: one folder at a time, folders first, with the way back to the project over it once it is
 * deeper. A tap opens a row, a long press (or a screen reader's custom action) its actions. Rename and
 * new entries edit in place; system back cancels them.
 */
@Composable
internal fun FilesTree(tree: TreeUiState, canWrite: Boolean, computer: String, onEvent: (FilesEvent) -> Unit) {
    Column(Modifier.fillMaxSize()) {
        if (tree.crumbs.size > 1) Crumbs(tree.crumbs, onGoTo = { onEvent(FilesEvent.GoTo(it)) })
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (val phase = tree.phase) {
                LoadPhase.Loading -> PageLoading("Loading")
                LoadPhase.NoProject -> PageNote("Pick a project to see its files.", title = "No project")
                LoadPhase.NoFolder -> NoFolderNote(computer, onEvent)
                is LoadPhase.Failed -> PageNote(phase.message, title = "Couldn't read this", action = "Try again", live = true) { onEvent(FilesEvent.Refresh) }
                LoadPhase.Ready ->
                    if (tree.rows.isEmpty() && tree.creating == null) {
                        PageNote("This folder is empty.")
                    } else {
                        FileList(tree = tree, canWrite = canWrite, onEvent = onEvent)
                    }
            }
        }
    }
}

/**
 * The project down to this folder. Every part but the last goes there. A deep path scrolls, starting
 * at its end, so the current folder stays in view.
 */
@Composable
private fun Crumbs(crumbs: List<Crumb>, onGoTo: (String) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState(), reverseScrolling = true)
            .padding(start = TroupeLayout.TextEdge - CRUMB_INSET, end = TroupeLayout.RowEnd - CRUMB_INSET),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        crumbs.forEachIndexed { index, crumb ->
            key(crumb.path) {
                if (index > 0) {
                    Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                }
                val current = index == crumbs.lastIndex
                val touch = if (current) {
                    Modifier.semantics { heading() }
                } else {
                    Modifier
                        .clickable(
                            interactionSource = null,
                            indication = null,
                            onClickLabel = "Go to ${crumb.label}",
                            role = Role.Button,
                            onClick = { onGoTo(crumb.path) },
                        )
                        .pressFill()
                }
                Box(touch.heightIn(min = TroupeTouch.Target).padding(horizontal = CRUMB_INSET), contentAlignment = Alignment.Center) {
                    Text(
                        text = crumb.label,
                        style = TroupeTheme.typography.control,
                        color = if (current) colors.foreground else colors.mutedForeground,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

private val CRUMB_INSET = 6.dp

@Composable
private fun FileList(tree: TreeUiState, canWrite: Boolean, onEvent: (FilesEvent) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 40.dp)) {
        val creating = tree.creating?.takeIf { canWrite }
        if (creating != null) {
            item(key = "new") {
                NewEntryRow(
                    kind = creating,
                    onCreate = { onEvent(FilesEvent.Create(creating, it)) },
                    onCancel = { onEvent(FilesEvent.StartCreate(null)) },
                )
            }
        }
        items(tree.rows, key = { it.path }) { row ->
            if (tree.renaming == row.path && canWrite) {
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

/** Icon and name; a changed file has its counts and letter at the end. Ignored entries are dimmed. */
@Composable
private fun FileRow(row: FileRowUi, onClick: () -> Unit, onLongClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val label = fileRowLabel(row)
    val git = row.git
    ListRow(
        title = row.name,
        onClick = onClick,
        modifier = Modifier
            .heightIn(min = TroupeLayout.SheetRow)
            .alpha(if (row.ignored) 0.5f else 1f)
            .semantics { contentDescription = label },
        weight = RowWeight.Old,
        meta = git?.let { diffCounts(it.added, it.removed, colors) },
        leading = {
            Icon(fileIcon(row.isDirectory), contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
        },
        trailing = git?.let { { GitLetter(it.word) } },
        onLongClick = onLongClick,
        onLongClickLabel = MORE_ACTIONS_LABEL,
    )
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
    SystemBackHandler(onBack = onCancel)
    // A file's name is selected up to its extension, so typing keeps the extension.
    val stemEnd = if (row.isDirectory) row.name.length else row.name.lastIndexOf('.').takeIf { it > 0 } ?: row.name.length
    InlineNameRow(
        icon = fileIcon(row.isDirectory),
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
    SystemBackHandler(onBack = onCancel)
    val folder = kind == NewEntry.Folder
    InlineNameRow(
        icon = fileIcon(isDirectory = folder),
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
            .heightIn(min = TroupeLayout.SheetRow)
            .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 4.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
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

private fun fileIcon(isDirectory: Boolean): ImageVector = if (isDirectory) TroupeIcons.Folder else TroupeIcons.FileText
