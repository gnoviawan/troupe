package dev.usetroupe.android.feature.chat.transcript

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.LocalScreenSliding
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.rememberMenuMotion
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdTable
import dev.usetroupe.android.feature.chat.transcript.markdown.TableGrid
import dev.usetroupe.android.feature.chat.transcript.markdown.TableToolbar
import dev.usetroupe.android.feature.chat.transcript.media.MediaLightbox
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem

/**
 * The chat transcript (`AgentChatPanel` + `ChatTimelineStage` on the phone): the restore states,
 * the empty hero or the transcript, then whatever the dock holds ([composer]). The chat's top bar
 * belongs to the shell.
 *
 * Overlays drawn here, each one back step, innermost first: the external-link confirm, the
 * fullscreen table, the long-press actions sheet, select-text mode.
 *
 * @param agentWork draws a [TranscriptRow.AgentWork] row (the agent-work unit owns it)
 * @param composer the dock under the transcript (the composer unit owns it); a failed or gone
 *   chat has none ([showsComposer])
 */
@Composable
fun ChatTranscriptScreen(
    state: ChatTranscriptUiState,
    onEvent: (TranscriptEvent) -> Unit,
    modifier: Modifier = Modifier,
    agentWork: @Composable (TranscriptRow.AgentWork) -> Unit = {},
    composer: @Composable () -> Unit = {},
) {
    val colors = TroupeTheme.colors
    var menuTarget by remember { mutableStateOf<MenuTarget?>(null) }
    var selectingKey by rememberSaveable { mutableStateOf<String?>(null) }
    var pendingLink by remember { mutableStateOf<String?>(null) }
    var fullscreenTable by remember { mutableStateOf<MdTable?>(null) }
    var lightbox by remember { mutableStateOf<LightboxTarget?>(null) }

    BackHandler(enabled = selectingKey != null && menuTarget == null && fullscreenTable == null && pendingLink == null && lightbox == null) {
        selectingKey = null
    }

    val actions = remember(onEvent) {
        MarkdownActions(
            onCopy = { onEvent(TranscriptEvent.Copy(it)) },
            onExternalLink = { pendingLink = it },
            onFilePath = { path, line -> onEvent(TranscriptEvent.OpenFilePath(path, line)) },
            onMedia = { items, index -> lightbox = LightboxTarget(items, index) },
            onFullscreenTable = { fullscreenTable = it },
        )
    }
    val positions = remember { MessagePositions() }
    val callbacks = remember(onEvent) {
        MessageCallbacks(
            onEvent = onEvent,
            openSheet = { menuTarget = MenuTarget(it, positions[it.key]) },
            exitSelect = { selectingKey = null },
            positions = positions,
        )
    }

    val phase = readyOnceLanded(state.phase)
    CompositionLocalProvider(LocalMarkdownActions provides actions) {
        Box(modifier.fillMaxSize().background(colors.terminalBg)) {
            Column(Modifier.fillMaxSize().imePadding()) {
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    if (phase != ChatPhase.Ready) {
                        ChatPhaseScreen(phase, onEvent, hostName = state.hostName, newChatDraft = state.newChatDraft)
                    } else {
                        // The row lambda captures only what rows draw with, not the whole state: a new
                        // state (every transcript update) keeps the same lambda, so rows that did not
                        // change skip.
                        val notesEnabled = state.notesEnabled
                        val filePathLinks = state.filePathLinks
                        val editEnabled = state.editEnabled
                        TimelineStage(
                            empty = state.rows.isEmpty() && !state.runningIndicator && state.thinking == null,
                            hero = { ChatEmptyState(state.hero) },
                            transcript = {
                                TranscriptList(
                                    state = state,
                                    onEvent = onEvent,
                                    row = { row ->
                                        TranscriptRowContent(
                                            row = row,
                                            selecting = row.key == selectingKey,
                                            notesEnabled = notesEnabled,
                                            filePathLinks = filePathLinks,
                                            editEnabled = editEnabled,
                                            callbacks = callbacks,
                                            agentWork = agentWork,
                                        )
                                    },
                                )
                            },
                        )
                    }
                }
                if (phase.showsComposer) composer()
            }

            MessageActionsSheet(
                target = menuTarget,
                notesEnabled = state.notesEnabled,
                editEnabled = state.editEnabled,
                onDismiss = { menuTarget = null },
                onSelectText = { selectingKey = it.key },
                onEvent = onEvent,
            )

            fullscreenTable?.let { table ->
                FullscreenTable(table, onExit = { fullscreenTable = null })
            }

            SheetHost(lightbox) { target ->
                val motion = rememberMenuMotion(visible = true)
                AboveHeader {
                    MediaLightbox(
                        items = target.items,
                        startIndex = target.index,
                        onDismiss = { lightbox = null },
                        onSave = { onEvent(TranscriptEvent.SaveMedia(it)) },
                        onShare = { onEvent(TranscriptEvent.ShareMedia(it)) },
                        motion = motion,
                    )
                }
            }

            SheetHost(pendingLink) { link ->
                TroupePhoneModal(
                    visible = true,
                    onDismissRequest = { pendingLink = null },
                    title = "Open external link?",
                    confirmLabel = "Open",
                    onConfirm = {
                        onEvent(TranscriptEvent.OpenExternalLink(link))
                        pendingLink = null
                    },
                    body = {
                        Text(
                            link,
                            style = TroupeTheme.typography.code,
                            color = TroupeTheme.colors.mutedForeground,
                            modifier = Modifier.heightIn(max = 160.dp).verticalScroll(rememberScrollState()),
                        )
                    },
                )
            }
        }
    }
}

/**
 * Holds back a transcript that loads while the page is still sliding in: composing its first rows
 * takes several frames, and the slide would drop them. One that was ready before the slide shows at
 * once, and so does every other phase.
 */
@Composable
private fun readyOnceLanded(phase: ChatPhase): ChatPhase {
    val sliding by LocalScreenSliding.current
    var shown by remember { mutableStateOf(phase) }
    if (phase != ChatPhase.Ready || !sliding) shown = phase
    return shown
}

/** The first message takes the hero's place: the hero clears first, then the transcript rises 8dp. */
@Composable
private fun TimelineStage(empty: Boolean, hero: @Composable () -> Unit, transcript: @Composable () -> Unit) {
    val reduced = TroupeTheme.reducedMotion
    val rise = with(LocalDensity.current) { 8.dp.roundToPx() }
    AnimatedContent(
        targetState = empty,
        transitionSpec = {
            if (reduced) {
                fadeIn(tween(0)) togetherWith fadeOut(tween(0))
            } else {
                (fadeIn(tween(STAGE_IN_MS, easing = TroupeEasing.Out)) + slideInVertically(tween(STAGE_IN_MS, easing = TroupeEasing.Out)) { rise }) togetherWith
                    fadeOut(tween(STAGE_OUT_MS, easing = TroupeEasing.Out))
            }
        },
        label = "timeline-stage",
        modifier = Modifier.fillMaxSize(),
    ) { isEmpty ->
        if (isEmpty) hero() else transcript()
    }
}

@Composable
private fun TranscriptRowContent(
    row: TranscriptRow,
    selecting: Boolean,
    notesEnabled: Boolean,
    filePathLinks: Boolean,
    editEnabled: Boolean,
    callbacks: MessageCallbacks,
    agentWork: @Composable (TranscriptRow.AgentWork) -> Unit,
) {
    when (row) {
        is TranscriptRow.User -> UserMessage(row, selecting, notesEnabled, editEnabled, callbacks)
        is TranscriptRow.Assistant -> AssistantMessage(row, selecting, notesEnabled, filePathLinks, callbacks)
        is TranscriptRow.AgentSwitch -> AgentSwitchSeparator(row)
        is TranscriptRow.AgentReloaded -> AgentReloadedDivider()
        is TranscriptRow.AgentWork -> agentWork(row)
    }
}

/**
 * The fullscreen table dialog (`chat-markdown-table.tsx:55-91`): edge to edge on `background`,
 * the toolbar top-end at 16dp (44dp buttons, Exit instead of Fullscreen), the table scrolling both
 * ways with 16x8 cells. System back exits.
 */
@Composable
private fun FullscreenTable(table: MdTable, onExit: () -> Unit) {
    val colors = TroupeTheme.colors
    BackHandler(onBack = onExit)
    Column(
        Modifier
            .fillMaxSize()
            .background(colors.background)
            // Taps never fall through to the transcript underneath.
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {}
            .windowInsetsPadding(WindowInsets.safeDrawing),
    ) {
        Row(Modifier.fillMaxWidth().padding(16.dp), horizontalArrangement = androidx.compose.foundation.layout.Arrangement.End) {
            TableToolbar(table, streaming = false, fullscreen = true, onExit = onExit, onFullscreen = {})
        }
        BoxWithConstraints(Modifier.fillMaxSize().padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
            val min = maxWidth
            Box(
                Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .horizontalScroll(rememberScrollState()),
                contentAlignment = Alignment.TopStart,
            ) {
                TableGrid(table, minWidth = min, cellPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp))
            }
        }
    }
}

private const val STAGE_IN_MS = 200
private const val STAGE_OUT_MS = 80

/** The lightbox's items (`lightboxItems` of one media run) and the one it opened on. */
private data class LightboxTarget(val items: List<ReplyMediaItem>, val index: Int)
