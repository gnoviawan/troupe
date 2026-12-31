package dev.usetroupe.android.feature.chat.transcript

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
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.LocalScreenSliding
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.feature.chat.transcript.cards.CardSheetLayer
import dev.usetroupe.android.feature.chat.transcript.cards.CardSheets
import dev.usetroupe.android.feature.chat.transcript.cards.CardsAhead
import dev.usetroupe.android.feature.chat.transcript.cards.LocalCardSheets
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdTable
import dev.usetroupe.android.feature.chat.transcript.markdown.TableGrid
import dev.usetroupe.android.feature.chat.transcript.markdown.TableToolbar
import dev.usetroupe.android.feature.chat.transcript.media.AttachmentPreview
import dev.usetroupe.android.feature.chat.transcript.media.AttachmentPreviewHost
import dev.usetroupe.android.feature.chat.transcript.media.LocalAgentWorks
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.keepsMedia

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
    var preview by remember { mutableStateOf<AttachmentPreview?>(null) }

    SystemBackHandler(enabled = selectingKey != null && menuTarget == null && fullscreenTable == null && pendingLink == null && preview == null) {
        selectingKey = null
    }

    val actions = remember(onEvent) {
        MarkdownActions(
            onCopy = { onEvent(TranscriptEvent.Copy(it)) },
            onExternalLink = { pendingLink = it },
            onFilePath = { path, line -> onEvent(TranscriptEvent.OpenFilePath(path, line)) },
            onMedia = { items, index -> preview = AttachmentPreview.Media(items, index) },
            onFullscreenTable = { fullscreenTable = it },
        )
    }
    val positions = remember { MessagePositions() }
    val callbacks = remember(onEvent) {
        MessageCallbacks(
            onEvent = onEvent,
            openSheet = { menuTarget = MenuTarget(it, positions[it.key]) },
            openAttachment = { preview = it },
            exitSelect = { selectingKey = null },
            positions = positions,
        )
    }

    val phase = readyOnceLanded(state.phase)
    val cardSheets = remember { CardSheets() }
    CompositionLocalProvider(
        LocalMarkdownActions provides actions,
        LocalCardSheets provides cardSheets,
        LocalMediaPlace provides state.place,
        LocalAgentWorks provides state.runningIndicator,
    ) {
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
                        if (state.rows.isEmpty() && !state.runningIndicator && state.thinking == null) {
                            ChatEmptyState(state.hero)
                        } else {
                            CardsAhead(state.rows, filePathLinks)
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
                        }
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

            AttachmentPreviewHost(
                preview = preview,
                onDismiss = { preview = null },
                onSave = if (keepsMedia) { { item -> onEvent(TranscriptEvent.SaveMedia(item)) } } else null,
                onShare = if (keepsMedia) { { item -> onEvent(TranscriptEvent.ShareMedia(item)) } } else null,
            )

            // Under the link question, which a link in one of them asks.
            CardSheetLayer(cardSheets)

            SheetHost(pendingLink) { link ->
                ConfirmSheet(
                    visible = true,
                    onDismissRequest = { pendingLink = null },
                    question = "Open this link?",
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
                            modifier = Modifier.padding(horizontal = LocalTextEdge.current).heightIn(max = 160.dp).verticalScroll(rememberScrollState()),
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
        is TranscriptRow.AgentWork -> TurnWork(row, callbacks, agentWork)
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
    SystemBackHandler(onBack = onExit)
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
