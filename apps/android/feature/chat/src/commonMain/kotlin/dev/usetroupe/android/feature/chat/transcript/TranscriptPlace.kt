package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import kotlin.math.abs
import kotlin.math.roundToInt

/** The list's top padding. With a bubble's own 8dp the first message stands 10dp under the header. */
internal val ListTop = 2.dp

/** The height of the fade over each end of the list. */
internal val EdgeFadeHeight = 24.dp

/** What a turn asks of the list it scrolls in. */
@Stable
internal class TranscriptPlace(
    private val listState: LazyListState,
    private val follow: FollowState,
    private val rowCount: () -> Int,
) {
    /** The list's viewport, for a row to find itself in. Plain: placement reads it, nothing observes it. */
    var viewport: LayoutCoordinates? = null

    /** How much of the top fade a turn's header at the top leaves: the fade would wash it out. */
    private var headerFade by mutableFloatStateOf(1f)
    private var fadeOwner: String? = null

    val atLiveEdge: Boolean get() = follow.pinned

    /**
     * How much of the list's top fade shows, [height] px high. At rest at the start of the chat there is
     * nothing above to fade out. [start] is the index of the first row that has a height.
     */
    fun topFade(start: Int, height: Float): Float =
        if (listState.firstVisibleItemIndex > start) headerFade else minOf(headerFade, listState.firstVisibleItemScrollOffset / height)

    fun topOf(row: LayoutCoordinates): Float? =
        viewport?.takeIf { it.isAttached }?.localPositionOf(row, Offset.Zero)?.y

    /** The header of [turn] sits [distance] fade heights from the list's top edge. */
    fun headerNearTop(turn: String, distance: Float) {
        if (distance < 1f) {
            fadeOwner = turn
            headerFade = distance
        } else {
            headerGone(turn)
        }
    }

    fun headerGone(turn: String) {
        if (fadeOwner != turn) return
        fadeOwner = null
        headerFade = 1f
    }

    /**
     * [part] of the row at the list's edge grows by [px] with the next measure. When its top is over the
     * edge, the list moves on by as much, so what stands under it does not move, and the answer is true.
     * Not while the list scrolls: it would stop there.
     */
    fun keepWhatIsUnder(part: LayoutCoordinates, px: Int): Boolean = Snapshot.withoutReadObservation {
        val info = listState.layoutInfo
        val first = info.visibleItemsInfo.firstOrNull { it.index == listState.firstVisibleItemIndex }
        val top = topOf(part)?.minus(info.beforeContentPadding)
        val overEdge = !follow.pinned && first != null && top != null && top < 0f && top >= first.offset
        if (overEdge && px != 0 && !listState.isScrollInProgress) {
            listState.requestScrollToItem(listState.firstVisibleItemIndex, (listState.firstVisibleItemScrollOffset + px).coerceAtLeast(0))
        }
        overEdge
    }

    /**
     * Puts the head of [turn] at the top of the list in the next frame. A [live] turn at the live
     * edge stays there: folded, it is the last row.
     */
    fun bringToTop(turn: String, live: Boolean) {
        val index = listState.layoutInfo.visibleItemsInfo.firstOrNull { it.key == turn }?.index ?: return
        if (!live) follow.unpin(rowCount())
        listState.requestScrollToItem(index)
    }
}

/** The list around a row; null where a row draws on its own (previews, screenshots). */
internal val LocalTranscriptPlace = staticCompositionLocalOf<TranscriptPlace?> { null }

/** Where an open turn's header stands inside its turn. */
@Stable
internal class StickyHeader {
    /** How far down its turn the header has moved to stay in view, in px; 0 in its own place. */
    var shift by mutableIntStateOf(0)

    /** The px of steps, from the first, that a fold leaves out: those above what was on screen. */
    var skipped by mutableIntStateOf(0)
        private set
    private var open = false

    /**
     * A fold from the middle of a turn closes over the rows on screen, not over the thousands of px
     * above them. [headTop] is where the header stands once the turn's head is at the list's top.
     */
    fun onFold(open: Boolean, headTop: Int) {
        if (open == this.open) return
        this.open = open
        skipped = if (!open && shift > 0) shift + headTop else 0
        if (!open) shift = 0
    }
}

/**
 * Keeps an open turn's header at the top of the list while its steps scroll under it. It moves
 * inside its own turn, so there is one header, the turn's end pushes it out, and the next turn's
 * takes over. Only placement and drawing follow the scroll; nothing recomposes.
 */
internal fun Modifier.stickToListTop(turn: String, header: StickyHeader, place: TranscriptPlace, background: Color, gutter: Dp): Modifier = this
    .zIndex(1f)
    .layout { measurable, constraints ->
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) {
            // Reading a position here runs this block again whenever the list moves the turn.
            val own = coordinates
            val top = own?.let(place::topOf)
            val room = (own?.parentLayoutCoordinates?.size?.height ?: 0) - placeable.height
            val shift = if (top == null) 0 else (-top).roundToInt().coerceIn(0, room.coerceAtLeast(0))
            header.shift = shift
            if (top != null) place.headerNearTop(turn, abs(top + shift) / EdgeFadeHeight.toPx())
            placeable.placeWithLayer(0, shift)
        }
    }
    .drawBehind {
        val shift = header.shift
        if (shift == 0) return@drawBehind
        val left = -gutter.toPx()
        val width = size.width - 2 * left
        val fade = EdgeFadeHeight.toPx()
        drawRect(background, Offset(left, 0f), Size(width, size.height))
        // The list's own fade is off now, so the steps fade out below the header instead.
        drawRect(
            Brush.verticalGradient(listOf(background, Color.Transparent), startY = size.height, endY = size.height + fade),
            Offset(left, size.height),
            Size(width, fade),
            alpha = (shift / fade).coerceAtMost(1f),
        )
    }

/** Leaves the first [px] of the content out, at the top. */
internal fun Modifier.skipTop(px: () -> Int): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints)
    val cut = px().coerceIn(0, placeable.height)
    layout(placeable.width, placeable.height - cut) { placeable.place(0, -cut) }
}
