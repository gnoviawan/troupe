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
import androidx.compose.foundation.layout.ColumnScope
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
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/**
 * New chat (`c-new-chat`): a 56dp bar with close and `New chat`; the project's recent chats (the
 * hero when there are none); then, above the keyboard, the shared [Composer]. System back closes it, innermost sheet first.
 *
 * @param composerModifier for the composer at the bottom of the page
 * @param autoFocus focus the prompt on open so the keyboard comes up (`AgentLauncher.tsx:2012-2013`)
 */
@Composable
fun NewChatLauncherScreen(
    state: LauncherUiState,
    onEvent: (LauncherEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    autoFocus: Boolean = true,
    voice: VoiceInput = rememberVoiceInput(state::dictationVocabulary),
    composerModifier: Modifier = Modifier,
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
            Composer(
                state = state.card(inputLabel = "Agent prompt"),
                onEvent = launcherEvents(onEvent),
                modifier = composerModifier.widthIn(max = 680.dp).composerRoot(top = 6.dp),
                editor = editor,
                voice = voice,
                focusRequester = focus,
                opening = rememberComposerOpening(open = true),
                band = launchBanner(state, onEvent),
                context = { NewChatContext(state, onEvent) },
            )
        }
        LauncherOverlays(state, onEvent)
    }
}

/**
 * Home's composer, on New chat's state and events. While it is open it dims the page over it, which is
 * the page's own ground laid over it in part. Home places it over its tab bar and gives [opening] to the
 * page ([closesComposer]); [LauncherOverlays] go over the whole screen.
 */
@Composable
fun HomeComposer(
    state: LauncherUiState,
    onEvent: (LauncherEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    voice: VoiceInput = rememberVoiceInput(state::dictationVocabulary),
    opening: ComposerOpening = rememberComposerOpening(),
    placeholder: String = state.placeholder,
) {
    val toLauncher = launcherEvents(onEvent)
    Composer(
        state = state.card(inputLabel = "Start a task").copy(placeholder = if (state.enabled) placeholder else state.placeholder),
        onEvent = { event ->
            if (event == ComposerCardEvent.Submit) opening.close()
            toLauncher(event)
        },
        modifier = modifier.dimsThePage(opening, TroupeTheme.colors.background).padding(horizontal = TroupeLayout.RaisedMargin),
        editor = editor,
        voice = voice,
        opening = opening,
        band = launchBanner(state, onEvent),
        context = { NewChatContext(state, onEvent) },
    )
}

private fun launchBanner(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit): (@Composable ColumnScope.() -> Unit)? =
    state.banner?.let { banner -> { LauncherBannerView(banner, onEvent) } }

private fun LauncherUiState.card(inputLabel: String) = ComposerCardState(
    draft = draft,
    picker = picker,
    assist = assist,
    menu = menu,
    placeholder = placeholder,
    inputLabel = inputLabel,
    sendMode = sendMode,
    sendLabel = if (sendMode == SendMode.Sending) sendMode.label else "Start chat",
    enabled = enabled,
)

/**
 * The card's events for the launcher. Send lets go of the field, so the keyboard leaves with the
 * page and not after it: a field that goes away with its page would hide it only then.
 */
@Composable
private fun launcherEvents(onEvent: (LauncherEvent) -> Unit): (ComposerCardEvent) -> Unit {
    val focus = LocalFocusManager.current
    return { card ->
        val event = card.toLauncher()
        if (event == LauncherEvent.Launch) focus.clearFocus()
        if (event != null) onEvent(event)
    }
}

/** Null for Stop and Steer: no turn runs before the chat starts. */
private fun ComposerCardEvent.toLauncher(): LauncherEvent? = when (this) {
    is ComposerCardEvent.DraftChanged -> LauncherEvent.DraftChanged(draft)
    ComposerCardEvent.Submit -> LauncherEvent.Launch
    ComposerCardEvent.Stop, ComposerCardEvent.Steer -> null
    ComposerCardEvent.OpenAdd -> LauncherEvent.OpenAddSheet
    is ComposerCardEvent.Assist -> LauncherEvent.Assist(event)
    is ComposerCardEvent.Picker -> LauncherEvent.Picker(event)
}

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
 * The sheets: Add, the project and workspace sheet the project chip opens (projects, then the
 * places the chat can run in when the project is a repository), and the agent and model sheet.
 */
@Composable
fun LauncherOverlays(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    val close = { onEvent(LauncherEvent.CloseSheet) }
    ComposerSheets(
        addOpen = state.sheet == LauncherSheet.Add,
        enabled = state.enabled,
        draft = state.draft,
        assist = state.assist,
        picker = state.picker,
        onClose = close,
        onAssist = { onEvent(LauncherEvent.Assist(it)) },
        onPicker = { onEvent(LauncherEvent.Picker(it)) },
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
                SheetRow(
                    title = "Quick chat",
                    subtitle = "No project folder",
                    icon = TroupeIcons.MessageSquare,
                    selected = state.projectId == null,
                    onClick = { onEvent(LauncherEvent.PickProject(null)) },
                )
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
            WorkspaceRows(ws, state.computerName, onEvent)
        }
    }
}
