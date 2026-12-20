package dev.usetroupe.android.feature.chat.composer

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * The full-screen new chat launcher (`AgentLauncher.tsx`, phone). A top row with the project
 * pick and `Close agent launcher`; the hero (mark + `What should we do in {project}?`) fills the
 * space above the bottom-anchored composer column: the card (banners, input, toolbar with `Start
 * agent chat`) and the worktree strip. System back closes it, innermost sheet first.
 *
 * @param autoFocus focus the prompt on open so the keyboard comes up (`AgentLauncher.tsx:2012-2013`)
 */
@Composable
fun NewChatLauncherScreen(
    state: LauncherUiState,
    onEvent: (LauncherEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    autoFocus: Boolean = true,
) {
    val colors = TroupeTheme.colors
    BackHandler { onEvent(LauncherEvent.Close) }
    val focus = remember { FocusRequester() }
    if (autoFocus) {
        LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    }
    val root = composerRootPadding(LauncherGutter, top = 0.dp)
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(Modifier.fillMaxSize().padding(root)) {
            LauncherTopRow(state, onEvent, Modifier.padding(top = statusTop + 8.dp))
            Hero(state.heroText, Modifier.weight(1f))
            Column(Modifier.fillMaxWidth().widthIn(max = 680.dp)) {
                ComposerCard(busy = false) {
                    state.banner?.let { LauncherBannerView(it, onEvent) }
                    ComposerInput(
                        draft = state.draft,
                        placeholder = state.placeholder,
                        enabled = state.enabled,
                        sending = state.launching,
                        contentDescription = "Agent prompt",
                        editor = editor,
                        focusRequester = focus,
                        onDraftChange = { onEvent(LauncherEvent.DraftChanged(it)) },
                        onSubmitShortcut = { if (state.canLaunch) onEvent(LauncherEvent.Launch) },
                    )
                    ComposerToolbar(
                        onAdd = { onEvent(LauncherEvent.OpenAddSheet) },
                        picker = state.picker,
                        onPicker = { onEvent(LauncherEvent.Picker(it)) },
                        addEnabled = state.enabled,
                    ) {
                        SendButton(
                            mode = if (state.canLaunch) SendMode.Send else SendMode.SendDisabled,
                            label = "Start agent chat",
                            onClick = { onEvent(LauncherEvent.Launch) },
                        )
                    }
                }
                state.workspace?.let { WorktreeStrip(it, onEvent) }
            }
        }
        LauncherOverlays(state, onEvent)
    }
}

/** The project pick on the left and the 44dp close button on the right (`overlay-chrome.tsx:46-58`). */
@Composable
private fun LauncherTopRow(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(modifier.fillMaxWidth().height(44.dp), verticalAlignment = Alignment.CenterVertically) {
        StripTrigger(
            icon = TroupeIcons.Folder,
            label = state.projectName ?: "Quick chat",
            description = "Project: ${state.projectName ?: "Quick chat"}",
            enabled = state.projects.isNotEmpty(),
            onClick = { onEvent(LauncherEvent.OpenProjects) },
            modifier = Modifier.weight(1f, fill = false),
        )
        Box(Modifier.weight(1f))
        TroupeIconButton(
            icon = TroupeIcons.X,
            contentDescription = "Close agent launcher",
            onClick = { onEvent(LauncherEvent.Close) },
            iconSize = 22.dp,
            tint = colors.mutedForeground,
        )
    }
}

/** The hero (`chat-start.tsx:43-100`): 20dp sides, 28dp below; the 56dp mark, 20dp gap, 22/28 heading. */
@Composable
private fun Hero(text: String, modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth().clipToBounds().padding(start = 4.dp, end = 4.dp, bottom = 28.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(20.dp, Alignment.CenterVertically),
    ) {
        TroupeMark(size = 56.dp)
        Text(
            text,
            style = TroupeTheme.typography.hero.copy(letterSpacing = (-0.015).em),
            color = TroupeTheme.colors.foreground,
            textAlign = TextAlign.Center,
            modifier = Modifier.semantics { heading() },
        )
    }
}

/**
 * A launcher status banner: `border`/60 under it, padding 12 / 20, a 15 medium title over a 15
 * muted body; 36dp buttons (filled or outline) beside it, or under it for sign-in.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LauncherBannerView(banner: LauncherBanner, onEvent: (LauncherEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val text: @Composable () -> Unit = {
        Column {
            Text(banner.title, style = TroupeTheme.typography.button, color = if (banner.body == null && banner.actions.isEmpty()) colors.mutedForeground else colors.foreground)
            banner.body?.let {
                Text(it, style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 4, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
            }
        }
    }
    val actions: @Composable () -> Unit = {
        banner.actions.forEach { action ->
            ComposerButton(
                onClick = { onEvent(LauncherEvent.BannerActionTapped(action.label)) },
                style = if (action.primary) ComposerButtonStyle.Primary else ComposerButtonStyle.Secondary,
                height = 36.dp,
                horizontalPadding = 12.dp,
                enabled = action.enabled,
            ) {
                when {
                    action.busy -> TroupeSpinner(size = 14.dp, tint = LocalContentColor.current)
                    action.icon == BannerIcon.Download -> Icon(TroupeIcons.Download, contentDescription = null, modifier = Modifier.size(14.dp))
                }
                ButtonLabel(action.label)
            }
        }
    }
    val chrome = Modifier
        .fillMaxWidth()
        .hairlineBottom(colors.border.copy(alpha = 0.6f), width = 1.dp)
        .padding(horizontal = 20.dp, vertical = 12.dp)
    if (banner.stacked) {
        Column(chrome, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            text()
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { actions() }
        }
    } else {
        Row(chrome, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { text() }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) { actions() }
        }
    }
}

/**
 * The phone worktree strip (Paper "2.6g", `launcher-classes.ts:31`): 40dp, 6dp sides, the
 * workspace pick on the left, the branch on the right.
 */
@Composable
private fun WorktreeStrip(workspace: LauncherWorkspace, onEvent: (LauncherEvent) -> Unit) {
    Row(
        Modifier.fillMaxWidth().height(40.dp).padding(horizontal = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StripTrigger(
            icon = workspaceIcon(workspace.mode),
            label = workspace.mode.label,
            description = "Workspace: ${workspace.mode.label}",
            onClick = { onEvent(LauncherEvent.OpenWorkspace) },
        )
        when (workspace.mode) {
            WorkspaceMode.Current -> StripItem(TroupeIcons.GitBranch, workspace.branch ?: "Detached HEAD")
            WorkspaceMode.New -> StripItem(TroupeIcons.GitBranch, workspace.baseBranch?.let { "from $it" } ?: "Base branch")
            WorkspaceMode.Existing -> StripItem(TroupeIcons.GitBranch, workspace.worktree ?: "Select worktree")
        }
    }
}

private fun workspaceIcon(mode: WorkspaceMode): ImageVector = when (mode) {
    WorkspaceMode.Current -> TroupeIcons.Folder
    WorkspaceMode.Existing -> TroupeIcons.FolderGit2
    WorkspaceMode.New -> TroupeIcons.FolderPlus
}

/** A strip trigger: 40dp, radius 10, 8dp sides, gap 8, a 16dp icon, 15 muted, a 12dp chevron. */
@Composable
private fun StripTrigger(
    icon: ImageVector,
    label: String,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(
        if (pressed) colors.muted else colors.muted.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "strip-trigger",
    )
    val ink = if (pressed) colors.foreground else colors.mutedForeground
    Row(
        modifier
            .height(40.dp)
            .background(bg, ControlShape)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = ink, modifier = Modifier.size(16.dp))
        Text(label, style = TroupeTheme.typography.row, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
        if (enabled) Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(12.dp))
    }
}

/** A read-only strip item: 16dp icon, 15 muted. */
@Composable
private fun StripItem(icon: ImageVector, label: String) {
    val colors = TroupeTheme.colors
    Row(Modifier.height(40.dp).padding(horizontal = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        Text(label, style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 1)
    }
}

@Composable
private fun LauncherOverlays(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    val close = { onEvent(LauncherEvent.CloseSheet) }
    TroupeMobileSheet(visible = state.sheet == LauncherSheet.Add, onDismissRequest = close, title = "Add to chat") {
        AddSheetRows(enabled = state.enabled, onTrigger = { onEvent(LauncherEvent.InsertTrigger(it)) })
    }
    TroupeMobileSheet(visible = state.sheet == LauncherSheet.Projects, onDismissRequest = close, title = "Projects") {
        if (state.projects.isEmpty()) {
            Text(
                "No projects on this computer yet. Add one in Troupe on the computer.",
                style = TroupeTheme.typography.row,
                color = TroupeTheme.colors.mutedForeground,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 16.dp),
            )
        } else {
            SheetGroup {
                state.projects.forEach { project ->
                    val current = project.id == state.projectId
                    SheetRow(
                        title = project.name,
                        leading = { EntryGlyph(project.name, logo = null, size = 18.dp) },
                        value = if (current) "Current" else null,
                        selected = current,
                        onClick = { onEvent(LauncherEvent.PickProject(project.id)) },
                    )
                }
            }
        }
    }
    val ws = state.workspace
    TroupeMobileSheet(visible = state.sheet == LauncherSheet.Workspace && ws != null, onDismissRequest = close, title = "Workspace") {
        if (ws != null) {
            SheetGroup {
                WorkspaceMode.entries.forEach { mode ->
                    val reason = ws.disabledReasons[mode]
                    SheetRow(
                        title = mode.label,
                        subtitle = reason,
                        icon = workspaceIcon(mode),
                        selected = mode == ws.mode,
                        enabled = reason == null,
                        onClick = { onEvent(LauncherEvent.PickWorkspace(mode)) },
                    )
                }
            }
        }
    }
    ModelSheet(state.picker, onEvent = { onEvent(LauncherEvent.Picker(it)) })
}
