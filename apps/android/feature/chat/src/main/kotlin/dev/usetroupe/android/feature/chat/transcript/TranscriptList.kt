package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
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
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/** The transcript's side gutter: v2 `.tx` pads 16dp each side (measured on flow-05 E1: text at 16dp). */
internal val ChatGutter = 16.dp

/** The thinking row's list key; never a row key (row keys come from the transcript). */
internal const val THINKING_ROW_KEY = "transcript:thinking"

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
 * The transcript scroller (`ChatMessageList` + `MessageScroller`): a LazyColumn with stable keys
 * that opens at the live edge, follows a growing reply while pinned, lets go on the first upward
 * scroll, keeps its place when older rows are prepended, and shows the jump button, the
 * older-history banner and the 24dp edge fades.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TranscriptList(
    state: ChatTranscriptUiState,
    onEvent: (TranscriptEvent) -> Unit,
    row: @Composable (TranscriptRow) -> Unit,
    modifier: Modifier = Modifier,
    listState: LazyListState = rememberLazyListState(initialFirstVisibleItemIndex = (state.rows.size - 1).coerceAtLeast(0)),
) {
    val colors = TroupeTheme.colors
    val density = LocalDensity.current
    val threshold = with(density) { TranscriptFollow.BOTTOM_THRESHOLD_DP.dp.roundToPx() }
    val rows = state.rows
    val follow = remember { FollowState(rows.size) }
    val rowCount by rememberUpdatedState(rows.size)
    val event by rememberUpdatedState(onEvent)
    val scope = rememberCoroutineScope()

    val connection = remember(listState, follow) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                // A finger moving down shows older rows: the reader lets go at once.
                if (source == NestedScrollSource.UserInput && available.y > 0f) follow.unpin(rowCount)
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
                if (available.y > 0f) follow.unpin(rowCount)
                return Velocity.Zero
            }
        }
    }

    // Keep the reader's place when the first visible row is re-keyed by a prepended page (see
    // `anchorAfterRekey`): otherwise the list stays at index 0, jumps to the top of the new page
    // and asks for the next page at once. The request applies before the next measure.
    val shown = remember { ShownRows() }
    if (shown.rows !== rows) {
        val old = shown.rows
        shown.rows = rows
        if (old != null && old.isNotEmpty() && !follow.pinned) {
            Snapshot.withoutReadObservation {
                val first = listState.firstVisibleItemIndex
                TranscriptFollow.anchorAfterRekey(old.map { it.key }, rows.map { it.key }, first)?.let { index ->
                    listState.requestScrollToItem(index, listState.firstVisibleItemScrollOffset)
                }
            }
        }
    }

    // Open at the live edge, then follow every change while pinned.
    LaunchedEffect(listState) {
        listState.scrollToEnd()
        snapshotFlow {
            val info = listState.layoutInfo
            val last = info.visibleItemsInfo.lastOrNull()
            // The viewport too: the dock above the composer growing (plan, strip, queue) shrinks the
            // list while its last row stays the same, and the live edge must stay in view.
            listOf(info.totalItemsCount, last?.index ?: -1, last?.size ?: 0, info.viewportEndOffset)
        }.collect {
            if (follow.pinned && listState.canScrollForward && !listState.isScrollInProgress) listState.scrollToEnd()
        }
    }

    // The keyboard opening jumps to the end once (`AgentChatPanel.tsx:316-337`).
    val imeVisible = WindowInsets.isImeVisible
    LaunchedEffect(imeVisible) {
        if (imeVisible) {
            follow.pinned = true
            listState.scrollToEnd()
        }
    }

    // Reverse infinite scroll for older history.
    LaunchedEffect(listState, state.olderHistory) {
        snapshotFlow {
            TranscriptFollow.shouldLoadOlder(
                firstVisibleIndex = listState.firstVisibleItemIndex,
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

    val baseTopPx = with(density) { ListTop.roundToPx() }
    val fits by remember(listState, baseTopPx) { derivedStateOf { TranscriptFollow.contentFits(listState.layoutInfo, baseTopPx) } }
    val banner = TranscriptFollow.banner(state.olderHistory, atLiveEdge = follow.pinned, fits = fits)

    Box(modifier.fillMaxSize()) {
        LazyColumn(
            state = listState,
            // "Load more" sits in the flow above the first row (v2 G3), so it covers none of them.
            contentPadding = PaddingValues(
                start = ChatGutter,
                end = ChatGutter,
                top = if (banner == OlderBanner.LoadMore) LoadMoreTop else ListTop,
                bottom = 24.dp,
            ),
            modifier = Modifier
                .fillMaxSize()
                // No live region: the shell announces turn events itself (`aria-live="off"` on the phone).
                .nestedScroll(connection),
        ) {
            items(rows, key = { it.key }, contentType = { it::class }) { item -> row(item) }
            state.thinking?.let { thinking ->
                item(key = THINKING_ROW_KEY, contentType = THINKING_ROW_KEY) { ThinkingRow(thinking, state.agent) }
            }
            if (state.editing) {
                item(key = EDITING_ROW_KEY, contentType = EDITING_ROW_KEY) { EditingNotice(Modifier.padding(top = 8.dp)) }
            }
        }
        EdgeFade(Modifier.align(Alignment.TopCenter), top = true, color = colors.terminalBg)
        EdgeFade(Modifier.align(Alignment.BottomCenter), top = false, color = colors.terminalBg)
        banner?.let { shown ->
            if (shown == OlderBanner.LoadMore) {
                LoadMoreBanner(onLoad = { onEvent(TranscriptEvent.LoadOlder) }, modifier = Modifier.align(Alignment.TopCenter))
            } else {
                OlderHistoryBanner(shown, onRetry = { onEvent(TranscriptEvent.LoadOlder) }, modifier = Modifier.align(Alignment.TopCenter))
            }
        }
        JumpToLatest(
            visible = showJump,
            unread = unread,
            onClick = {
                scope.launch {
                    val last = listState.layoutInfo.totalItemsCount - 1
                    if (last >= 0) listState.animateScrollToItem(last)
                    listState.scrollToEnd()
                    follow.pinned = true
                    onEvent(TranscriptEvent.ReachedLiveEdge)
                }
            },
            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp),
        )
    }
}

/** The rows the list last composed; not state, only compared on the next composition. */
private class ShownRows {
    var rows: List<TranscriptRow>? = null
}

/** `h-6` gradient from `terminal-bg` to transparent (`ChatMessageList.tsx:557-558`). */
@Composable
private fun EdgeFade(modifier: Modifier, top: Boolean, color: Color) {
    val brush = if (top) Brush.verticalGradient(listOf(color, Color.Transparent)) else Brush.verticalGradient(listOf(Color.Transparent, color))
    Box(modifier.fillMaxWidth().height(24.dp).background(brush))
}

/**
 * `OlderHistoryBanner`: 28dp from the top, a 6dp-radius `terminal-bg` pill, 12x4, 8dp gap, muted
 * text. Copy is verbatim.
 */
@Composable
internal fun OlderHistoryBanner(banner: OlderBanner, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .padding(top = 28.dp)
            .clip(TroupeRadii.MdShape)
            .background(colors.terminalBg)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(horizontal = 12.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val text = TroupeTheme.typography.caption
        when (banner) {
            OlderBanner.Loading -> {
                TroupeSpinner(size = 12.dp)
                Text("Loading earlier messages", style = text, color = colors.mutedForeground)
            }
            OlderBanner.Error -> {
                Text("Earlier messages did not load.", style = text, color = colors.mutedForeground)
                OutlineXsButton("Try again", onRetry)
            }
            OlderBanner.StartOfChat -> Text("Start of this chat", style = text, color = colors.mutedForeground)
            OlderBanner.LoadMore -> Unit
        }
    }
}

/** The list's top padding; with "Load more" shown, the pill's 16dp inset, 44dp and an 8dp gap. */
private val ListTop = 24.dp
private val LoadMoreTop = 68.dp

/**
 * v2 G3 "Older messages · Load more": the history glyph and muted 14/20 words with "Load more"
 * in the foreground, on a `terminal-bg` pill so it reads over the rows it floats on. The whole
 * pill is the 44dp tap target.
 */
@Composable
internal fun LoadMoreBanner(onLoad: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val text = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    Row(
        modifier
            .padding(top = 16.dp)
            .heightIn(min = 44.dp)
            .clip(TroupeRadii.Full)
            .background(colors.terminalBg)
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

/**
 * The jump pill (v2 G3 `.jump`): 36dp tall, 18dp radius, `popover` with the large shadow, the
 * ArrowDown 16dp then "3 new messages" at 14sp (or "Latest" with nothing unread), 10dp before the
 * glyph and 14dp after the words; the touch target is 48dp. Enters with opacity, 0.96 scale and an
 * 8dp rise on the chat spring (stiffness 520, damping 30, mass 0.8); with unread rows a ping ring
 * pulses behind it.
 */
@Composable
internal fun JumpToLatest(visible: Boolean, unread: Int, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val rise = with(LocalDensity.current) { 8.dp.roundToPx() }
    // CSS spring (k=520, c=30, m=0.8) as a unit-mass spring: stiffness k/m, ratio c/(2*sqrt(k*m)).
    val springFloat = spring<Float>(dampingRatio = 0.735f, stiffness = 650f)
    val springOffset = spring<androidx.compose.ui.unit.IntOffset>(dampingRatio = 0.735f, stiffness = 650f)
    AnimatedVisibility(
        visible = visible,
        modifier = modifier,
        enter = if (reduced) {
            fadeIn(snap())
        } else {
            fadeIn(springFloat) + scaleIn(springFloat, initialScale = 0.96f) + slideInVertically(springOffset) { rise }
        },
        exit = if (reduced) fadeOut(snap()) else fadeOut(spring(stiffness = Spring.StiffnessMedium)) + slideOutVertically(springOffset) { rise },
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
                if (unread > 0 && !reduced) PingRing(colors.foreground.copy(alpha = 0.2f), pill)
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

/** A softer `animate-ping` for a wide pill: scale 1 -> 1.3 and fade out, 1s, forever. */
@Composable
private fun androidx.compose.foundation.layout.BoxScope.PingRing(color: Color, shape: androidx.compose.ui.graphics.Shape) {
    val t by rememberInfiniteTransition(label = "ping").animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(1000, easing = LinearEasing), RepeatMode.Restart),
        label = "ping-phase",
    )
    Box(
        Modifier
            .matchParentSize()
            .graphicsLayer {
                val s = 1f + 0.3f * t
                scaleX = s
                scaleY = s
                alpha = 1f - t
            }
            .background(color, shape),
    )
}
