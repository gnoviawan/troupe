package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.feature.projects.shell.CenteredNote
import dev.usetroupe.android.feature.projects.shell.MetaDot
import dev.usetroupe.android.feature.projects.shell.ShellCardShape
import dev.usetroupe.android.feature.projects.shell.ShellHairline
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.pressedRowFill
import dev.usetroupe.android.feature.projects.shell.shellCard

/**
 * The Changes segment (mockup `f-changes`): the branch chip with its upstream, then Staged and
 * Changes as cards whose rows stage or unstage with a 44dp square button. A tap opens the diff.
 */
@Composable
internal fun ChangesList(changes: ChangesUiState, readOnly: Boolean, onEvent: (FilesEvent) -> Unit) {
    Column(Modifier.fillMaxSize()) {
        if (changes.phase == LoadPhase.Ready) {
            BranchRow(
                branch = changes.branch,
                upstream = changes.upstream,
                onClick = { onEvent(FilesEvent.BranchSheet(true)) },
            )
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (val phase = changes.phase) {
                LoadPhase.Loading -> FilesLoading()
                LoadPhase.NoProject -> CenteredNote("Pick a project to see its changes")
                is LoadPhase.Failed -> FilesFailed(phase.message, onRetry = { onEvent(FilesEvent.Refresh) })
                LoadPhase.Ready ->
                    if (changes.clean) {
                        CenteredNote("No changes. Everything is committed.")
                    } else {
                        ChangeSections(changes = changes, writable = !readOnly && changes.busy == null, onEvent = onEvent)
                    }
            }
        }
    }
}

/** `.f-brow`: the branch chip opens the branch sheet; the upstream follows it, muted. */
@Composable
private fun BranchRow(branch: String?, upstream: String?, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(20.dp)
    val name = branch ?: "Detached HEAD"
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .widthIn(max = 240.dp)
                .heightIn(min = TroupeTouch.Target)
                .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
                .semantics { contentDescription = "Branch $name, switch branch" },
            contentAlignment = Alignment.CenterStart,
        ) {
            Row(
                Modifier
                    .heightIn(min = 40.dp)
                    .border(TroupeHairline.Thin, colors.popoverEdge, shape)
                    .padding(start = 12.dp, end = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(7.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(TroupeIcons.GitBranch, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
                Text(
                    text = name,
                    style = ShellText.chipOn,
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            }
        }
        if (upstream != null) {
            Text(text = "·", style = ShellText.chip, color = colors.mutedForeground)
            Text(
                text = upstream,
                style = FilesText.chipNumeric,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
    }
}

@Composable
private fun ChangeSections(changes: ChangesUiState, writable: Boolean, onEvent: (FilesEvent) -> Unit) {
    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(bottom = 8.dp),
    ) {
        if (changes.staged.isNotEmpty()) {
            SectionHeader(
                label = "Staged · ${changes.staged.size}",
                action = "Unstage all",
                enabled = writable,
                onAction = { onEvent(FilesEvent.UnstageAll) },
            )
            ChangeCard(rows = changes.staged, writable = writable, onEvent = onEvent)
        }
        if (changes.unstaged.isNotEmpty()) {
            SectionHeader(
                label = "Changes · ${changes.unstaged.size}",
                action = "Stage all",
                enabled = writable,
                onAction = { onEvent(FilesEvent.StageAll) },
            )
            ChangeCard(rows = changes.unstaged, writable = writable, onEvent = onEvent)
        }
    }
}

/** `.f-sec`: the section label and its bulk action. */
@Composable
private fun SectionHeader(label: String, action: String, enabled: Boolean, onAction: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 16.dp, top = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            style = ShellText.sectionLabel,
            color = colors.mutedForeground,
            maxLines = 1,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
        Box(
            Modifier
                .heightIn(min = TroupeTouch.Target)
                .clickable(interactionSource = null, indication = null, enabled = enabled, role = Role.Button, onClick = onAction)
                .padding(horizontal = 4.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = action,
                style = ShellText.sectionLabel,
                color = if (enabled) colors.secondaryForeground else colors.disabledForeground,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun ChangeCard(rows: List<ChangeRowUi>, writable: Boolean, onEvent: (FilesEvent) -> Unit) {
    Column(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .shellCard()
            .clip(ShellCardShape),
    ) {
        rows.forEachIndexed { index, row ->
            key(row.path) {
                if (index > 0) ShellHairline(start = 58.dp)
                ChangeRow(row = row, writable = writable, onEvent = onEvent)
            }
        }
    }
}

/** One changed file: the word, the folder and the counts, then − (staged) or + (not staged). */
@Composable
private fun ChangeRow(row: ChangeRowUi, writable: Boolean, onEvent: (FilesEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val label = buildList {
        add(row.name)
        add(row.word.label)
        if (row.dir.isNotEmpty()) add("in ${row.dir}")
        diffWords(row.added, row.removed).takeIf { it.isNotEmpty() }?.let { add(it) }
    }.joinToString(", ")
    Row(
        Modifier
            .fillMaxWidth()
            .background(pressedRowFill(interaction))
            .clickable(
                interactionSource = interaction,
                indication = null,
                onClickLabel = "Show the diff",
                role = Role.Button,
                onClick = { onEvent(FilesEvent.OpenChange(row)) },
            )
            .semantics { contentDescription = label }
            .heightIn(min = 64.dp)
            .padding(start = 14.dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FileGlyph(icon = fileIcon(row.name, isDirectory = false), tint = colors.mutedForeground)
        Column(Modifier.weight(1f)) {
            Text(
                text = row.name,
                style = ShellText.rowTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(
                Modifier.padding(top = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(text = row.word.label, style = ShellText.meta, color = row.word.ink(colors), maxLines = 1)
                if (row.dir.isNotEmpty()) {
                    MetaDot()
                    Text(
                        text = row.dir,
                        style = ShellText.meta,
                        color = colors.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                }
                DiffCounts(row.added, row.removed)
            }
        }
        StageButton(
            icon = if (row.staged) TroupeIcons.Minus else TroupeIcons.Plus,
            label = if (row.staged) "Unstage ${row.name}" else "Stage ${row.name}",
            enabled = writable,
            onClick = { onEvent(if (row.staged) FilesEvent.Unstage(row) else FilesEvent.Stage(row)) },
        )
    }
}

/** `.f-stg`: a 44dp square secondary button. */
@Composable
private fun StageButton(icon: ImageVector, label: String, enabled: Boolean, onClick: () -> Unit) {
    TroupeButton(
        onClick = onClick,
        modifier = Modifier.semantics { contentDescription = label },
        variant = TroupeButtonVariant.Secondary,
        size = TroupeButtonSize.Icon,
        enabled = enabled,
    ) {
        Icon(icon, contentDescription = null, tint = TroupeTheme.colors.secondaryForeground, modifier = Modifier.size(20.dp))
    }
}

/**
 * `.f-cm`, pinned above the tab bar: the summary and the folded description, the last outcome, then
 * Commit (the one primary button) and Push. A clean tree keeps Push and the outcome only.
 */
@Composable
internal fun CommitBox(changes: ChangesUiState, readOnly: Boolean, onEvent: (FilesEvent) -> Unit) {
    val push = changes.push
    val outcome = changes.outcome
    val showCommit = !changes.clean
    if (!showCommit && push == null && outcome == null) return
    val idle = !readOnly && changes.busy == null
    Column(
        Modifier
            .padding(start = 10.dp, end = 10.dp, top = 6.dp, bottom = 8.dp)
            .fillMaxWidth()
            .shellCard(RoundedCornerShape(18.dp))
            .padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (showCommit) MessageFields(changes = changes, enabled = !readOnly, onEvent = onEvent)
        if (outcome != null) OutcomeLine(outcome)
        if (showCommit || push != null) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (showCommit) {
                    BusyButton(
                        label = changes.commit.label,
                        icon = TroupeIcons.Check,
                        busy = changes.busy == GitBusy.Committing,
                        enabled = idle && changes.commit.enabled,
                        variant = TroupeButtonVariant.Primary,
                        onClick = { onEvent(FilesEvent.Commit) },
                        modifier = Modifier.weight(1f),
                    )
                }
                if (push != null) {
                    BusyButton(
                        label = push.label,
                        icon = TroupeIcons.ArrowUp,
                        busy = changes.busy == GitBusy.Pushing,
                        enabled = idle && push.enabled,
                        // With nothing to commit, Push is the one action left, so it takes the row.
                        variant = if (showCommit) TroupeButtonVariant.Secondary else TroupeButtonVariant.Primary,
                        onClick = { onEvent(FilesEvent.Push) },
                        modifier = if (showCommit) Modifier else Modifier.weight(1f),
                    )
                }
            }
        }
    }
}

@Composable
private fun BusyButton(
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
        Text(
            text = label,
            style = LocalTextStyle.current,
            color = LocalContentColor.current,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** `.f-msg`: the summary, then the description behind its toggle. */
@Composable
private fun MessageFields(changes: ChangesUiState, enabled: Boolean, onEvent: (FilesEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(12.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .border(TroupeHairline.Thin, colors.fieldBorder, shape)
            .padding(horizontal = 12.dp, vertical = 2.dp),
    ) {
        MessageField(
            value = changes.summary,
            onValueChange = { onEvent(FilesEvent.Summary(it)) },
            placeholder = "Commit message",
            style = ShellText.body,
            singleLine = true,
            enabled = enabled,
            focusOnEntry = false,
        )
        if (changes.descriptionOpen) {
            MessageField(
                value = changes.description,
                onValueChange = { onEvent(FilesEvent.Description(it)) },
                placeholder = "Description (optional)",
                style = ShellText.chip,
                singleLine = false,
                enabled = enabled,
                focusOnEntry = changes.description.isEmpty(),
            )
        } else {
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = TroupeTouch.Floor)
                    .clickable(
                        interactionSource = null,
                        indication = null,
                        enabled = enabled,
                        onClickLabel = "Add a description",
                        role = Role.Button,
                        onClick = { onEvent(FilesEvent.ToggleDescription) },
                    ),
                contentAlignment = Alignment.CenterStart,
            ) {
                Text(text = "Description (optional)", style = ShellText.chip, color = colors.mutedForeground, maxLines = 1)
            }
        }
    }
}

@Composable
private fun MessageField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    style: TextStyle,
    singleLine: Boolean,
    enabled: Boolean,
    focusOnEntry: Boolean,
) {
    val colors = TroupeTheme.colors
    val textStyle = style.copy(color = if (enabled) colors.foreground else colors.disabledForeground)
    val focus = remember { FocusRequester() }
    if (focusOnEntry) LaunchedEffect(Unit) { focus.requestFocus() }
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        enabled = enabled,
        singleLine = singleLine,
        maxLines = if (singleLine) 1 else 6,
        textStyle = textStyle,
        cursorBrush = SolidColor(colors.foreground),
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.Sentences,
            imeAction = if (singleLine) ImeAction.Done else ImeAction.Default,
        ),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = TroupeTouch.Floor)
            .focusRequester(focus)
            .semantics { contentDescription = placeholder },
        decorationBox = { inner ->
            Box(Modifier.padding(vertical = 10.dp), contentAlignment = Alignment.CenterStart) {
                if (value.isEmpty()) {
                    Text(text = placeholder, style = textStyle, color = colors.mutedForeground, maxLines = 1)
                }
                inner()
            }
        },
    )
}

/** The last commit or push, in words; a failure carries the destructive dot. */
@Composable
private fun OutcomeLine(outcome: GitOutcome) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (outcome.failed) Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
        Text(
            text = outcome.text,
            style = ShellText.meta,
            color = if (outcome.failed) colors.destructive else colors.mutedForeground,
            modifier = Modifier.weight(1f),
        )
    }
}
