package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.WordsField
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * The branch sheet: the current branch, Create branch (a name field and Create and switch once open),
 * then the local branches; a tap switches. Remote branches are counted, not listed.
 */
@Composable
internal fun BranchSheet(sheet: BranchSheetUi, busy: GitBusy?, off: String?, onEvent: (FilesEvent) -> Unit) {
    val writable = off == null && busy == null
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(FilesEvent.BranchSheet(false)) },
        title = "Switch branch",
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        // The branches come late, and a search leaves only some of them.
        tall = { true },
        pinned = {
            if (sheet.creating) {
                CreateBranchForm(sheet = sheet, writable = writable, onEvent = onEvent)
            } else {
                SheetRow(
                    title = "Create branch",
                    icon = TroupeIcons.Plus,
                    enabled = writable,
                    reason = off,
                    onClick = { onEvent(FilesEvent.StartCreateBranch(true)) },
                )
            }
            SheetSearchField(
                value = sheet.query,
                onValueChange = { onEvent(FilesEvent.BranchQuery(it)) },
                placeholder = "Find a branch",
                label = "Find a branch",
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            )
        },
    ) {
        if (sheet.loading) {
            Box(Modifier.fillMaxWidth().heightIn(min = 96.dp), contentAlignment = Alignment.Center) {
                TroupeSpinner(size = 20.dp, tint = TroupeTheme.colors.mutedForeground)
            }
        } else {
            BranchList(sheet = sheet, switching = busy == GitBusy.Switching, writable = writable, onEvent = onEvent)
        }
    }
}

@Composable
private fun BranchList(sheet: BranchSheetUi, switching: Boolean, writable: Boolean, onEvent: (FilesEvent) -> Unit) {
    val query = sheet.query.trim()
    val current = sheet.current
    val spinner: @Composable () -> Unit = { TroupeSpinner(size = 16.dp, tint = TroupeTheme.colors.mutedForeground) }
    val matches = (listOfNotNull(current) + sheet.local.filter { it != current })
        .filter { query.isEmpty() || it.contains(query, ignoreCase = true) }
    matches.forEach { name ->
        key(name) {
            SheetRow(
                title = name,
                subtitle = sheet.upstream.takeIf { name == current },
                icon = TroupeIcons.GitBranch,
                leading = if (switching && name == current) spinner else null,
                selected = name == current,
                enabled = writable || name == current,
                onClick = if (name == current) null else ({ onEvent(FilesEvent.SwitchBranch(name)) }),
            )
        }
    }
    if (matches.isEmpty() && query.isNotEmpty()) RowNote("No branch matches \"$query\"")
    if (sheet.remoteCount > 0) {
        RowNote(if (sheet.remoteCount == 1) "1 remote branch on the computer" else "${sheet.remoteCount} remote branches on the computer")
    }
}

/** The open Create branch tile: a name field, focused on entry, and Create and switch. */
@Composable
private fun CreateBranchForm(sheet: BranchSheetUi, writable: Boolean, onEvent: (FilesEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    val canCreate = writable && sheet.newName.isNotBlank()
    SystemBackHandler { onEvent(FilesEvent.StartCreateBranch(false)) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 44.dp)
                .background(colors.background, TroupeRadii.XlShape)
                .border(TroupeHairline.Regular, colors.input, TroupeRadii.XlShape)
                .padding(horizontal = 14.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            WordsField(
                value = sheet.newName,
                onValueChange = { onEvent(FilesEvent.NewBranchName(it)) },
                singleLine = true,
                textStyle = style,
                cursorBrush = SolidColor(colors.foreground),
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    imeAction = ImeAction.Done,
                ),
                keyboardActions = KeyboardActions(onDone = { if (canCreate) onEvent(FilesEvent.CreateBranch) }),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(focus)
                    .semantics { contentDescription = "New branch name" },
                decorationBox = { inner ->
                    Box(contentAlignment = Alignment.CenterStart) {
                        if (sheet.newName.isEmpty()) {
                            Text(text = "New branch name", style = style, color = colors.mutedForeground, maxLines = 1)
                        }
                        inner()
                    }
                },
            )
        }
        TroupeButton(
            text = "Create and switch",
            onClick = { onEvent(FilesEvent.CreateBranch) },
            enabled = canCreate,
            leadingIcon = TroupeIcons.GitBranch,
            modifier = Modifier.fillMaxWidth(),
        )
        TroupeButton(
            text = "Cancel",
            onClick = { onEvent(FilesEvent.StartCreateBranch(false)) },
            variant = TroupeButtonVariant.Ghost,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}
