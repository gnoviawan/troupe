package dev.usetroupe.android.feature.projects.files

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.text.BasicTextField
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.ShellText

/**
 * The branch sheet (mockup `f-branch`): the current branch in the pick-one fill, Create branch (a
 * name field and Create and switch once open), Find a branch, then the local branches that match.
 * A tap switches. Remote branches are counted, not listed.
 */
@Composable
internal fun BranchSheet(sheet: BranchSheetUi, busy: GitBusy?, readOnly: Boolean, onEvent: (FilesEvent) -> Unit) {
    val writable = !readOnly && busy == null
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(FilesEvent.BranchSheet(false)) },
        title = "Branch",
        // The name and search fields bring the keyboard up: the sheet sits on it.
        modifier = Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)),
        bodySpacing = 10.dp,
    ) {
        sheet.current?.let { current ->
            val switching: (@Composable () -> Unit)? = if (busy == GitBusy.Switching) {
                { TroupeSpinner(size = 16.dp, tint = TroupeTheme.colors.mutedForeground) }
            } else {
                null
            }
            SheetGroup {
                SheetRow(
                    title = current,
                    subtitle = listOfNotNull("Current", sheet.upstream).joinToString(" · "),
                    icon = TroupeIcons.GitBranch,
                    leading = switching,
                    selected = true,
                )
            }
        }
        if (sheet.creating) {
            CreateBranchForm(sheet = sheet, writable = writable, onEvent = onEvent)
        } else {
            SheetGroup {
                SheetRow(
                    title = "Create branch",
                    icon = TroupeIcons.Plus,
                    enabled = writable,
                    onClick = { onEvent(FilesEvent.StartCreateBranch(true)) },
                )
            }
        }
        SheetSearchField(
            value = sheet.query,
            onValueChange = { onEvent(FilesEvent.BranchQuery(it)) },
            placeholder = "Find a branch",
            label = "Find a branch",
        )
        if (sheet.loading) {
            Box(Modifier.fillMaxWidth().heightIn(min = 96.dp), contentAlignment = Alignment.Center) {
                TroupeSpinner(size = 20.dp, tint = TroupeTheme.colors.mutedForeground)
            }
        } else {
            BranchList(sheet = sheet, writable = writable, onEvent = onEvent)
        }
    }
}

@Composable
private fun BranchList(sheet: BranchSheetUi, writable: Boolean, onEvent: (FilesEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val query = sheet.query.trim()
    val matches = sheet.local.filter { it != sheet.current && (query.isEmpty() || it.contains(query, ignoreCase = true)) }
    when {
        matches.isNotEmpty() -> SheetGroup(label = "Branches") {
            matches.forEach { name ->
                key(name) {
                    SheetRow(
                        title = name,
                        icon = TroupeIcons.GitBranch,
                        enabled = writable,
                        onClick = { onEvent(FilesEvent.SwitchBranch(name)) },
                    )
                }
            }
        }
        query.isNotEmpty() -> SheetNote("No branch matches \"$query\"")
    }
    if (sheet.remoteCount > 0) {
        SheetNote(
            if (sheet.remoteCount == 1) "1 remote branch on the computer" else "${sheet.remoteCount} remote branches on the computer",
        )
    }
}

@Composable
private fun SheetNote(text: String) {
    Text(
        text = text,
        style = ShellText.meta,
        color = TroupeTheme.colors.mutedForeground,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp),
    )
}

/** The open Create branch tile: a name field, focused on entry, and Create and switch. */
@Composable
private fun CreateBranchForm(sheet: BranchSheetUi, writable: Boolean, onEvent: (FilesEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    val canCreate = writable && sheet.newName.isNotBlank()
    BackHandler { onEvent(FilesEvent.StartCreateBranch(false)) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 44.dp)
                .background(colors.background, TroupeRadii.XlShape)
                .border(TroupeHairline.Regular, colors.input, TroupeRadii.XlShape)
                .padding(horizontal = 14.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            BasicTextField(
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
