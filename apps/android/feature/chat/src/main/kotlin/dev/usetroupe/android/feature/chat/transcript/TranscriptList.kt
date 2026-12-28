package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.cards.CardReading
import dev.usetroupe.android.feature.chat.transcript.cards.LocalCardReading
import dev.usetroupe.android.core.design.troupeShadow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/** The transcript's side gutter: v3 `.tx` pads 20dp each side. */
internal val ChatGutter = 20.dp

/** The thinking row's list key; never a row key (row keys come from the transcript). */
internal const val THINKING_ROW_KEY = "transcript:thinking"

/** The key of the first row, which says where older history stands. */
internal const val OLDER_ROW_KEY = "transcript:older"

/** The list index of the first transcript row, under the older-history row. */
private const val FIRST_ROW = 1

/** The Edit and resend notice's list key. */
internal const val EDITING_ROW_KEY = "transcript:editing"

/** The reader's place relative to the live edge. Plain state, owned by the list. */
@Stable
internal class FollowState(rowCount: Int) {
    var pinned by mutableStateOf(true)
    var rowsWhenUnpinned by mutableIntStateOf(rowCount)

    fun unpin(rowCount: Int) {
        if (!pinned) return
        pinned = false
        rowsWhenUnpinned = rowCount
    }
}

/**
 * Opens on the list's last row, so one layout fills the screen up from the live edge. A row further
 * up would leave the end below the screen, and scrolling there would lay the list out again.
 */
@Composable
internal fun rememberTranscriptListState(state: ChatTranscriptUiState): LazyListState {
    return rememberLazyListState(initialFirstVisibleItemIndex = state.lastIndex)
}

private val ChatTranscriptUiState.lastIndex: Int
    get() = FIRST_ROW + rows.size + listOf(thinking != null, editing).count { it } - 1

/**
 * The transcript scroller (`ChatMessageList` + `MessageScroller`): a LazyColumn with stable keys
 * that opens at the live edge, follows a growing reply while pinned, lets go on the first upward
 * scroll, keeps its place when older rows are prepended, and shows the older-history row, the jump
 * button and the 24dp edge fades.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TranscriptList(
    state: ChatTranscriptUiState,
    onEvent: (TranscriptEvent) -> Unit,
    row: @Composable (TranscriptRow) -> Unit,
    modifier: Modifier = Modifier,
    listState: LazyListState = rememberTranscriptListState(state),
) {
    val colors = TroupeTheme.colors
    val density = LocalDensity.current
    val threshold = with(density) { TranscriptFollow.BOTTOM_THRESHOLD_DP.dp.roundToPx() }
    val rows = state.rows
    val follow = remember { FollowState(rows.size) }
    val rowCount by rememberUpdatedState(rows.size)
    val event by rememberUpdatedState(onEvent)
    val scope = rememberCoroutineScope()
    val reading = remember { CardReading() }

    val connection = remember(listState, follow) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                // A finger moving down shows older rows: the reader lets go at once. At the very top
                // there are none, and a list that fits could never pin again.
                if (source == NestedScrollSource.UserInput && available.y > 0f && listState.canScrollBackward) follow.unpin(rowCount)
                return Offset.Zero
            }

            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (!follow.pinned && consumed.y < 0f) {
                    val distance = TranscriptFollow.distanceFromEnd(listState.layoutInfo)
                    if (TranscriptFollow.repins(towardNewer = true, distancePx = distance, thresholdPx = threshold)) {
                        follow.pinned = true
                        event(TranscriptEvent.ReachedLiveEdge)
                    }
                }
                return Offset.Zero
            }

            override suspend fun onPreFling(available: Velocity): Velocity {
                if (available.y > 0f && listState.canScrollBackward) follow.unpin(rowCount)
                return Velocity.Zero
            }
        }
    }

    val fits = remember(listState) { derivedStateOf { TranscriptFollow.contentFits(listState.layoutInfo) } }
    val outgrown = remember { mutableStateOf(false) }

    // Keep the reader's place when the first visible row is re-keyed by a prepended page (see
    // `anchorAfterRekey`): otherwise the list stays at index 0, jumps to the top of the new page
    // and asks for the next page at once. The request applies before the next measure.
    val shown = remember { ShownRows() }
    // Sending brings the reader to the end, in the frame that shows the message. One that a card sends late may not.
    if (shown.pendingKey != state.pendingKey) {
        shown.pendingKey = state.pendingKey
        if (state.pendingKey != null && !reading.staysForMessage) {
            follow.pinned = true
            Snapshot.withoutReadObservation { listState.requestScrollToItem(state.lastIndex) }
        }
    }
    if (shown.rows !== rows) {
        val old = shown.rows.orEmpty().map { it.key }
        if (old.isNotEmpty() && !follow.pinned) {
            val new = rows.map { it.key }
            Snapshot.withoutReadObservation {
                val first = listState.firstVisibleItemIndex - FIRST_ROW
                if (first >= 0) {
                    TranscriptFollow.anchorAfterRekey(old, new, first)?.let { index ->
                        listState.requestScrollToItem(FIRST_ROW + index, listState.firstVisibleItemScrollOffset)
                    }
                } else {
                    TranscriptFollow.landedBelow(old, new)?.let { index ->
                        val top = listState.layoutInfo.visibleItemsInfo.firstOrNull { it.index == FIRST_ROW }?.offset ?: 0
                        listState.requestScrollToItem(FIRST_ROW + index, -top)
                    }
                }
            }
        }
    }
    shown.rows = rows

    // Follow every change while pinned. It opens at the last row (`rememberTranscriptListState`), and from there at its end.
    LaunchedEffect(listState) {
        snapshotFlow {
            val info = listState.layoutInfo
            val last = info.visibleItemsInfo.lastOrNull()
            // The viewport too: the dock above the composer growing (plan, strip, queue) shrinks the
            // list while its last row stays the same, and the live edge must stay in view.
            listOf(info.totalItemsCount, last?.index ?: -1, last?.size ?: 0, info.viewportEndOffset, listState.canScrollForward)
        }.collect {
            if (!fits.value) outgrown.value = true
            // Folding a turn can bring the end up to a reader who had let go of it.
            if (!listState.canScrollForward) follow.pinned = true
            if (follow.pinned && listState.canScrollForward && !listState.isScrollInProgress) {
                if (reading.holds) follow.unpin(rowCount) else listState.requestEnd()
            }
        }
    }

    // The keyboard opening jumps to the end once (`AgentChatPanel.tsx:316-337`), but not for a card's own field.
    val imeVisible = WindowInsets.isImeVisible
    LaunchedEffect(imeVisible) {
        if (imeVisible && !reading.typing) {
            follow.pinned = true
            listState.requestEnd()
        }
    }

    // Reverse infinite scroll for older history.
    LaunchedEffect(listState, state.olderHistory) {
        snapshotFlow {
            TranscriptFollow.shouldLoadOlder(
                firstVisibleRow = listState.firstVisibleItemIndex - FIRST_ROW,
                scrollable = listState.canScrollForward || listState.canScrollBackward,
                pinned = follow.pinned,
                history = state.olderHistory,
            )
        }.distinctUntilChanged().collect { if (it) event(TranscriptEvent.LoadOlder) }
    }

    val showJump by remember(listState, follow, threshold) {
        derivedStateOf { TranscriptFollow.showJump(follow.pinned, TranscriptFollow.distanceFromEnd(listState.layoutInfo), threshold) }
    }
    val unread = if (follow.pinned) 0 else TranscriptFollow.unread(rows.size, follow.rowsWhenUnpinned)

    val older = { fits: Boolean -> TranscriptFollow.olderRow(state.olderHistory, fits, atLiveEdge = follow.pinned, outgrown = outgrown.value) }
    val place = remember(listState, follow) { TranscriptPlace(listState, follow, rowCount = { rowCount }) }

    Box(modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalTranscriptPlace provides place, LocalCardReading provides reading) {
            LazyColumn(
                state = listState,
                contentPadding = PaddingValues(start = ChatGutter, end = ChatGutter, top = ListTop, bottom = 24.dp),
                modifier = Modifier
                    .fillMaxSize()
                    .onPlaced { place.viewport = it }
                    // No live region: the shell announces turn events itself (`aria-live="off"` on the phone).
                    .nestedScroll(connection),
            ) {
                // Always row 0, empty when it has nothing to say: the rows keep their indexes, and what
                // it reads of the scroll recomposes it alone, only while it is on screen.
                item(key = OLDER_ROW_KEY, contentType = OLDER_ROW_KEY) {
                    older(fits.value)?.let { OlderHistoryRow(it, onLoad = { onEvent(TranscriptEvent.LoadOlder) }) }
                }
                items(rows, key = { it.key }, contentType = { it::class }) { item -> row(item) }
                state.thinking?.let { thinking ->
                    item(key = THINKING_ROW_KEY, contentType = THINKING_ROW_KEY) { ThinkingRow(thinking, state.agent) }
                }
                if (state.editing) {
                    item(key = EDITING_ROW_KEY, contentType = EDITING_ROW_KEY) { EditingNotice(Modifier.padding(top = 8.dp)) }
                }
            }
        }
        // Not [fits]: a derived state that is worked out while the list is placed wakes whoever watches the list, in the middle of it.
        val topFade = Modifier.graphicsLayer {
            val start = if (older(TranscriptFollow.contentFits(listState.layoutInfo)) == null) FIRST_ROW else 0
            alpha = place.topFade(start, height = EdgeFadeHeight.toPx())
        }
        EdgeFade(Modifier.align(Alignment.TopCenter).then(topFade), top = true, color = colors.terminalBg)
        EdgeFade(Modifier.align(Alignment.BottomCenter), top = false, color = colors.terminalBg)
        JumpToLatest(
            visible = showJump,
            unread = unread,
            onClick = {
                scope.launch {
                    val last = listState.layoutInfo.totalItemsCount - 1
                    if (last >= 0) listState.animateScrollToItem(last)
                    listState.requestEnd()
                    follow.pinned = true
                    onEvent(TranscriptEvent.ReachedLiveEdge)
                }
            },
            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp),
        )
    }
}

/** What the list last composed; not state, only compared on the next composition. */
private class ShownRows {
    var rows: List<TranscriptRow>? = null
    var pendingKey: String? = null
}

/** `h-6` gradient from `terminal-bg` to transparent (`ChatMessageList.tsx:557-558`). */
@Composable
private fun EdgeFade(modifier: Modifier, top: Boolean, color: Color) {
    val brush = if (top) Brush.verticalGradient(listOf(color, Color.Transparent)) else Brush.verticalGradient(listOf(Color.Transparent, color))
    Box(modifier.fillMaxWidth().height(EdgeFadeHeight).background(brush))
}

/**
 * The list's first row: what `OlderHistoryBanner` says, in the flow above the first message.
 * Loading, the error and the start of the chat stand equally tall, so a page that lands or fails
 * moves nothing.
 */
@Composable
internal fun OlderHistoryRow(older: OlderRow, onLoad: () -> Unit, modifier: Modifier = Modifier) {
    if (older == OlderRow.LoadMore) {
        Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { LoadMoreButton(onLoad) }
        return
    }
    val colors = TroupeTheme.colors
    val text = TroupeTheme.typography.caption
    Row(
        modifier
            .fillMaxWidth()
            .padding(bottom = 16.dp)
            .heightIn(min = 28.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when (older) {
            OlderRow.Loading -> {
                TroupeSpinner(size = 12.dp)
                Text("Loading earlier messages", style = text, color = colors.mutedForeground)
            }
            OlderRow.Error -> {
                Text("Earlier messages did not load.", style = text, color = colors.mutedForeground)
                OutlineXsButton("Try again", onLoad)
            }
            else -> Text("Start of this chat", style = text, color = colors.mutedForeground)
        }
    }
}

/**
 * v2 G3 "Older messages · Load more": the history glyph and muted 14/20 words with "Load more" in
 * the foreground. The whole pill is the 44dp tap target.
 */
@Composable
private fun LoadMoreButton(onLoad: () -> Unit) {
    val colors = TroupeTheme.colors
    val text = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    Row(
        Modifier
            .heightIn(min = 44.dp)
            .clip(TroupeRadii.Full)
            .clickable(role = Role.Button, onClickLabel = "Load older messages", onClick = onLoad)
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.History, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        Text(
            buildAnnotatedString {
                append("Older messages · ")
                withStyle(SpanStyle(color = colors.foreground)) { append("Load more") }
            },
            style = text,
            color = colors.mutedForeground,
        )
    }
}

/** `Button variant=outline size=xs`: 28dp tall, 6dp radius, 8dp padding, 1dp border. */
@Composable
private fun OutlineXsButton(label: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        Modifier
            .height(28.dp)
            .clip(TroupeRadii.MdShape)
            .background(if (pressed) colors.muted else colors.background)
            .border(1.dp, colors.border, TroupeRadii.MdShape)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = TroupeTheme.typography.caption, color = colors.foreground)
    }
}

private const val PILL_OUT_MS = 120

/**
 * The jump pill (v2 G3 `.jump`): 36dp tall, 18dp radius, `popover` with the large shadow, the
 * ArrowDown 16dp then "3 new messages" at 14sp (or "Latest" with nothing unread), 10dp before the
 * glyph and 14dp after the words; the touch target is 48dp. It comes and goes with scrolling, so it
 * moves little: the status rail's 150ms fade and grow, 120ms out.
 */
@Composable
internal fun JumpToLatest(visible: Boolean, unread: Int, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val open = tween<Float>(TroupeDurations.QUICK, easing = TroupeEasing.SmoothOut)
    AnimatedVisibility(
        visible = visible,
        modifier = modifier,
        enter = if (reduced) EnterTransition.None else fadeIn(open) + scaleIn(open, initialScale = 0.97f),
        exit = if (reduced) ExitTransition.None else fadeOut(tween(PILL_OUT_MS, easing = TroupeEasing.SmoothOut)),
    ) {
        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        val pill = RoundedCornerShape(18.dp)
        Box(
            Modifier
                .heightIn(min = 48.dp)
                .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
                .semantics(mergeDescendants = true) { contentDescription = TranscriptFollow.jumpLabel(unread) },
            contentAlignment = Alignment.Center,
        ) {
            Box(contentAlignment = Alignment.Center) {
                Row(
                    Modifier
                        .height(36.dp)
                        .troupeShadow(TroupeTheme.shadows.md, pill, if (pressed) colors.muted else colors.popover)
                        .padding(start = 10.dp, end = 14.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(TroupeIcons.ArrowDown, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(16.dp))
                    Text(
                        TranscriptFollow.jumpText(unread),
                        style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp, fontFeatureSettings = "tnum"),
                        color = colors.foreground,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
