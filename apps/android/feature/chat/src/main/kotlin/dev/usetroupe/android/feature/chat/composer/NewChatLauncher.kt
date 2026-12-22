package dev.usetroupe.android.feature.chat.composer

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/** The agent chip's spoken label, the same as Home's chip; the E2E flows match on it. */
fun agentChipDescription(agentName: String): String = "Agent $agentName, change agent"

/** The model chip's label before the chat starts and its models are known. */
const val DEFAULT_MODEL_LABEL = "Default model"

/**
 * New chat (`c-new-chat`): a 56dp bar with close and `New chat`; the project's recent chats (the
 * hero when there are none); then, above the keyboard, the composer card (banner, input, `+`, the
 * agent and model chips, Send) and the context row (project and workspace, branch). System back
 * closes it, innermost sheet first.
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
    voice: VoiceInput = rememberVoiceInput(),
) {
    val colors = TroupeTheme.colors
    BackHandler { onEvent(LauncherEvent.Close) }
    val focus = remember { FocusRequester() }
    if (autoFocus) {
        LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    }
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(Modifier.fillMaxSize()) {
            LauncherTopBar(onClose = { onEvent(LauncherEvent.Close) }, modifier = Modifier.padding(top = statusTop))
            if (state.recent.isEmpty()) {
                Hero(state, Modifier.weight(1f))
            } else {
                RecentChats(state, onEvent, Modifier.weight(1f))
            }
            Column(Modifier.fillMaxWidth().widthIn(max = 680.dp).padding(composerRootPadding(DockGutter, top = 6.dp))) {
                state.menu?.let { menu ->
                    InlineMenuPanel(
                        menu,
                        state.assist,
                        onAssist = { onEvent(LauncherEvent.Assist(it)) },
                        onPicker = { onEvent(LauncherEvent.Picker(it)) },
                        modifier = Modifier.padding(bottom = 8.dp),
                    )
                }
                if (state.menu == null) ContextStrip(state, onEvent)
                if (voice.phase == VoicePhase.Blocked) MicBlockedBanner(onAllow = voice::allow)
                val listening = voice.phase as? VoicePhase.Listening
                if (listening != null) {
                    ComposerCard {
                        VoiceWaveRow(listening)
                        VoiceToolbar(listening, onCancel = voice::cancel, onUse = {
                            val words = voice.use()
                            if (words.isNotBlank()) onEvent(LauncherEvent.DraftChanged(state.draft.insertDictation(words)))
                        })
                    }
                } else ComposerCard {
                    state.banner?.let { LauncherBannerView(it, onEvent) }
                    AttachmentStrip(state.draft.attachments, state.assist.local.notice, enabled = state.enabled) { onEvent(LauncherEvent.Assist(it)) }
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
                    LauncherToolbar(state, onEvent, voice)
                }
            }
        }
        LauncherOverlays(state, onEvent)
    }
}

/** The dock's side gutter (`.dock`: 10dp), or the side safe area when it is wider. */
private val DockGutter = 10.dp

/** `.ab`: 56dp, 8dp sides; the 44dp close in `secondary-foreground`, then the 16/22 medium title. */
@Composable
private fun LauncherTopBar(onClose: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().height(56.dp).padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(
            icon = TroupeIcons.X,
            contentDescription = "Close new chat",
            onClick = onClose,
            iconSize = 22.dp,
            tint = TroupeTheme.colors.secondaryForeground,
        )
        Text(
            "New chat",
            style = TroupeTheme.typography.sheetTitle.copy(lineHeight = 22.sp),
            color = TroupeTheme.colors.foreground,
            modifier = Modifier.padding(horizontal = 4.dp).semantics { heading() },
        )
    }
}

/**
 * The empty start (chat v2 A1, `chat-start.tsx:43-100`): the picked agent's logo, "What should we
 * build?" and where the chat will run. Shown when the target has no chats yet.
 */
@Composable
private fun Hero(state: LauncherUiState, modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth().clipToBounds().padding(start = 20.dp, end = 20.dp, bottom = 28.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        EntryGlyph(state.picker.agentName, state.picker.logo, size = 44.dp)
        Text(
            state.heroText,
            style = TroupeTheme.typography.hero.copy(letterSpacing = (-0.015).em),
            color = TroupeTheme.colors.foreground,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 16.dp).semantics { heading() }.testTag("launcher-hero"),
        )
        state.heroDetail?.let {
            Text(
                it,
                style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
                color = TroupeTheme.colors.mutedForeground,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
    }
}

private val RecentCardShape = RoundedCornerShape(16.dp)

/** `Recent in {project}` (`.sh`, 4dp above) over a `.list` card of the latest chats. */
@Composable
private fun RecentChats(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
        Text(
            state.recentTitle,
            style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium),
            color = colors.mutedForeground,
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 6.dp).semantics { heading() },
        )
        Column(
            Modifier
                .padding(horizontal = 12.dp)
                .fillMaxWidth()
                .troupeShadow(TroupeTheme.shadows.composer, RecentCardShape, fill = colors.card)
                .then(if (colors.isDark) Modifier.border(TroupeHairline.Thin, colors.border, RecentCardShape) else Modifier)
                .clip(RecentCardShape)
                .testTag("launcher-recent"),
        ) {
            state.recent.forEachIndexed { index, chat ->
                key(chat.id) {
                    if (index > 0) {
                        Box(Modifier.fillMaxWidth().padding(start = 58.dp).height(TroupeHairline.Thin).background(colors.border))
                    }
                    RecentRow(chat, onClick = { onEvent(LauncherEvent.OpenRecent(chat.id)) })
                }
            }
        }
    }
}

/**
 * `.list .row`: 60dp min, padding 10 / 14, gap 12; a 32dp radius-9 `secondary` tile with the
 * agent's 18dp logo; the title 15/21 medium over the status (a muted spinner while working, a
 * dot otherwise) and the time, 13/18 muted.
 */
@Composable
private fun RecentRow(chat: LauncherRecentChat, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(if (pressed) colors.secondary else Color.Transparent, tween(120), label = "recent-fill")
    val meta = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val tile = RoundedCornerShape(9.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .background(fill)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = chat.label }
            .heightIn(min = 60.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(32.dp)
                .troupeShadow(TroupeTheme.shadows.composer, tile, fill = colors.secondary)
                .then(if (colors.isDark) Modifier.border(TroupeHairline.Thin, colors.border, tile) else Modifier),
            contentAlignment = Alignment.Center,
        ) {
            EntryGlyph(chat.agentName ?: chat.title, chat.agentLogo, size = 18.dp)
        }
        Column(Modifier.weight(1f)) {
            Text(
                chat.title,
                style = TroupeTheme.typography.row.copy(lineHeight = 21.sp, fontWeight = FontWeight.Medium),
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                val tone = when (chat.status) {
                    RecentStatus.NeedsYou -> colors.warning
                    RecentStatus.Failed -> colors.destructive
                    RecentStatus.Working, RecentStatus.Done -> colors.mutedForeground
                }
                when (chat.status) {
                    RecentStatus.Working -> TroupeSpinner(size = 13.dp, tint = colors.mutedForeground)
                    RecentStatus.NeedsYou, RecentStatus.Failed -> Box(Modifier.size(6.dp).background(tone, TroupeRadii.Full))
                    RecentStatus.Done -> Unit
                }
                Text(chat.status.word, style = meta, color = tone, maxLines = 1)
                chat.time?.let {
                    Text("·", style = meta, color = colors.mutedForeground.copy(alpha = 0.5f))
                    Text(it, style = meta, color = colors.mutedForeground, maxLines = 1)
                }
            }
        }
    }
}

/**
 * The launcher's toolbar (`.cmp .tools`): `+`, the agent chip (logo, name), the model chip
 * (name), a spacer, then Send. Both chips open the agent and model sheet; the chips shrink and
 * truncate before Send moves.
 */
@Composable
private fun LauncherToolbar(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit, voice: VoiceInput) {
    val focus = LocalFocusManager.current
    val picker = state.picker
    val open = {
        focus.clearFocus()
        onEvent(LauncherEvent.Picker(ModelPickerEvent.Open))
    }
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 8.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ToolbarIconButton(
            icon = TroupeIcons.Plus,
            contentDescription = "Add to chat",
            modifier = Modifier.testTag("composer-add"),
            enabled = state.enabled,
            onClick = {
                focus.clearFocus()
                onEvent(LauncherEvent.OpenAddSheet)
            },
        )
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            PickerChip(
                label = picker.agentName,
                description = agentChipDescription(picker.agentName),
                onClick = open,
                logo = picker.logo,
                showLogo = true,
                enabled = picker.enabled,
                modifier = Modifier.weight(1f, fill = false).testTag("agent-picker"),
            )
            PickerChip(
                label = picker.label,
                description = "Model ${picker.label}, change model",
                onClick = open,
                enabled = picker.enabled,
                pending = picker.pending,
                modifier = Modifier.weight(1f, fill = false).testTag("model-picker"),
            )
        }
        if (voice.phase != VoicePhase.Unavailable) MicButton(enabled = state.enabled, onClick = voice::start)
        SendButton(
            mode = if (state.canLaunch) SendMode.Send else SendMode.SendDisabled,
            label = "Start agent chat",
            onClick = { onEvent(LauncherEvent.Launch) },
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

/** What the context chip says after the project: the workspace, when the project is a repository. */
fun contextDetail(workspace: LauncherWorkspace?): String? = workspace?.mode?.label

/** The branch on the right of the context row, when known. */
fun contextBranch(workspace: LauncherWorkspace?): String? = when (workspace?.mode) {
    null -> null
    WorkspaceMode.Current -> workspace.branch
    WorkspaceMode.New -> workspace.baseBranch?.let { "from $it" }
    WorkspaceMode.Existing -> workspace.worktree
}

/**
 * The quiet strip over the composer, only on a new chat (chat v2 A1): the computer, the project
 * chip that opens the project and workspace sheet, and the branch. After the first message they
 * move to the chat header. Hidden while an `@` or `/` menu is open, which takes its place.
 */
@Composable
private fun ContextStrip(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    val project = state.projectName ?: "Quick chat"
    val enabled = state.projects.isNotEmpty() || state.workspace != null
    val focus = LocalFocusManager.current
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 2.dp).testTag("launcher-strip"),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        state.computerName?.let { StripChip(TroupeIcons.Monitor, it, "Computer $it") }
        ContextChip(
            project = project,
            detail = contextDetail(state.workspace),
            enabled = enabled,
            // The sheet sits at the bottom of the screen, so the keyboard would cover it.
            onClick = {
                focus.clearFocus()
                onEvent(LauncherEvent.OpenProjects)
            },
            modifier = Modifier.weight(1f, fill = false),
        )
        (contextBranch(state.workspace) ?: state.branch)?.let { StripChip(TroupeIcons.GitBranch, it, "Branch $it") }
    }
}

/** A read-only strip chip: a 13dp glyph and 13sp muted text in the chip's ring. */
@Composable
private fun StripChip(icon: ImageVector, label: String, description: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .heightIn(min = 48.dp)
            .semantics(mergeDescendants = true) { contentDescription = description },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .height(34.dp)
                .border(TroupeHairline.Thin, colors.popoverEdge, ContextChipShape)
                .padding(horizontal = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
            Text(
                label,
                style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp),
                color = colors.secondaryForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.widthIn(max = 160.dp),
            )
        }
    }
}

private val ContextChipShape = RoundedCornerShape(17.dp)

/** `.c-ctxchip`: 34dp, radius 17, padding 12 / 10, an edge ring; a 15dp folder, 13 medium, the dim detail, a chevron. */
@Composable
private fun ContextChip(project: String, detail: String?, enabled: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(if (pressed) colors.foreground.copy(alpha = 0.06f) else Color.Transparent, tween(120), label = "context-chip")
    val style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp)
    Row(
        modifier
            .heightIn(min = 48.dp)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = listOfNotNull("Project $project", detail).joinToString(", ") + ", change" }
            .testTag("launcher-context"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .height(34.dp)
                .background(bg, ContextChipShape)
                .border(TroupeHairline.Thin, colors.popoverEdge, ContextChipShape)
                .padding(start = 12.dp, end = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(TroupeIcons.Folder, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(15.dp))
            Text(
                project,
                style = style.copy(fontWeight = FontWeight.Medium),
                color = colors.secondaryForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            detail?.let { Text("· $it", style = style, color = colors.mutedForeground, maxLines = 1) }
            if (enabled) Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        }
    }
}

private fun workspaceIcon(mode: WorkspaceMode): ImageVector = when (mode) {
    WorkspaceMode.Current -> TroupeIcons.Folder
    WorkspaceMode.Existing -> TroupeIcons.FolderGit2
    WorkspaceMode.New -> TroupeIcons.FolderPlus
}

/**
 * The sheets: Add, the project and workspace sheet the context chip opens (projects, then the
 * workspace modes when the project is a repository), and the agent and model sheet.
 */
@Composable
private fun LauncherOverlays(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    val close = { onEvent(LauncherEvent.CloseSheet) }
    val onAssist: (AssistEvent) -> Unit = { onEvent(LauncherEvent.Assist(it)) }
    val pick = rememberAttachmentPickers(onAssist)
    AddToChatSheet(
        visible = state.sheet == LauncherSheet.Add,
        enabled = state.enabled,
        assist = state.assist,
        attached = state.draft.attachments.mapTo(HashSet()) { it.id },
        onDismiss = close,
        onPick = { source ->
            close()
            pick(source)
        },
        onAssist = onAssist,
    )
    val ws = state.workspace
    TroupeMobileSheet(
        visible = state.sheet == LauncherSheet.Projects || (state.sheet == LauncherSheet.Workspace && ws != null),
        onDismissRequest = close,
        title = if (ws != null) "Project and workspace" else "Project",
    ) {
        if (state.projects.isEmpty()) {
            Text(
                "No projects on this computer yet. Add one in Troupe on the computer.",
                style = TroupeTheme.typography.row,
                color = TroupeTheme.colors.mutedForeground,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 16.dp),
            )
        } else {
            SheetGroup(label = if (ws != null) "Project" else null) {
                state.projects.forEach { project ->
                    val current = project.id == state.projectId
                    SheetRow(
                        title = project.name,
                        leading = { EntryGlyph(project.name, logo = null, size = 18.dp) },
                        selected = current,
                        onClick = { onEvent(LauncherEvent.PickProject(project.id)) },
                    )
                }
            }
        }
        if (ws != null) {
            SheetGroup(label = "Workspace") {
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
