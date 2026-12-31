package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.lazy.LazyListLayoutInfo
import androidx.compose.foundation.lazy.LazyListState

/**
 * The stick-to-bottom rules of `components/ui/message-scroller.tsx` as pure functions:
 * - pinned while the end is within 48dp (`BOTTOM_THRESHOLD_PX`, `:15,174-176`);
 * - the reader lets go on the first upward scroll they cause, not after crossing the threshold;
 *   scrolling back down to within 48dp pins again (`:157-183`);
 * - unread = rows added since the reader was last pinned (`:130-136`);
 * - the jump button shows when not pinned and the content overflows the end by more than 48dp.
 */
internal object TranscriptFollow {
    const val BOTTOM_THRESHOLD_DP = 48

    /** Pixels of content past the viewport end; [Int.MAX_VALUE] when the last row is not laid out. */
    fun distanceFromEnd(info: LazyListLayoutInfo): Int {
        if (info.totalItemsCount == 0) return 0
        val last = info.visibleItemsInfo.lastOrNull() ?: return 0
        if (last.index < info.totalItemsCount - 1) return Int.MAX_VALUE
        return (last.offset + last.size + info.afterContentPadding - info.viewportEndOffset).coerceAtLeast(0)
    }

    fun showJump(pinned: Boolean, distancePx: Int, thresholdPx: Int): Boolean = !pinned && distancePx > thresholdPx

    /**
     * Every row is laid out and together they fit the viewport: the list cannot scroll for its
     * content, so it can never reach its top by scrolling. The older-history row does not count, so
     * showing it does not change the answer.
     */
    fun contentFits(info: LazyListLayoutInfo): Boolean {
        val visible = info.visibleItemsInfo
        if (visible.size < info.totalItemsCount) return false
        val first = visible.firstOrNull { it.key != OLDER_ROW_KEY } ?: return true
        val extent = visible.last().offset + visible.last().size - first.offset
        return extent <= info.viewportSize.height - info.beforeContentPadding - info.afterContentPadding
    }

    /** A user scroll toward newer content that ends within the threshold pins again. */
    fun repins(towardNewer: Boolean, distancePx: Int, thresholdPx: Int): Boolean = towardNewer && distancePx <= thresholdPx

    fun unread(rowCount: Int, rowCountWhenUnpinned: Int): Int = (rowCount - rowCountWhenUnpinned).coerceAtLeast(0)

    /** The unread badge, capped at "99+". */
    fun badge(count: Int): String = if (count > 99) "99+" else count.toString()

    /** The jump button's spoken label (`message-scroller.tsx:441-443`). */
    fun jumpLabel(unread: Int): String = if (unread > 0) "Scroll to latest ($unread new)" else "Scroll to latest"

    /**
     * Where the reader's first visible row went when [new] keys replaced [old] keys, for the one
     * case LazyColumn cannot follow by itself: the first visible key is gone. Older history does
     * that: the leading turn's work row is keyed by its first item until the page above brings its
     * user message, then by that message. The row after it in [old] that survived marks the place,
     * stepped back by the rows between. Null when the first visible key survived (the list keeps
     * its place by key) or nothing after it did.
     */
    fun anchorAfterRekey(old: List<String>, new: List<String>, firstVisible: Int): Int? {
        if (firstVisible !in old.indices) return null
        val index = HashMap<String, Int>(new.size * 2)
        new.forEachIndexed { i, key -> index[key] = i }
        if (old[firstVisible] in index) return null
        for (j in firstVisible + 1 until old.size) {
            val at = index[old[j]] ?: continue
            return (at - (j - firstVisible)).coerceAtLeast(0)
        }
        return null
    }

    /**
     * Where the first row of [old] went, for a reader who had the older-history row on screen when a
     * page landed: that row stays first, so the list would jump to the top of the new page. Null
     * when nothing landed above it.
     */
    fun landedBelow(old: List<String>, new: List<String>): Int? {
        val first = old.firstOrNull() ?: return null
        val at = new.indexOf(first).takeIf { it >= 0 } ?: anchorAfterRekey(old, new, 0)
        return at?.takeIf { it > 0 }
    }

    /**
     * Fetch older history when the first row is on screen, the list scrolls, the reader is not
     * pinned, the head is not loaded and no page is in flight (`ChatMessageList.tsx:308-327`).
     * [firstVisibleRow] is -1 on the older-history row.
     */
    fun shouldLoadOlder(firstVisibleRow: Int, scrollable: Boolean, pinned: Boolean, history: OlderHistory): Boolean =
        firstVisibleRow <= 0 && scrollable && !pinned && !history.atHead && history.phase == OlderHistoryPhase.Idle

    /**
     * What the list's first row says about older history (the states of `OlderHistoryBanner.tsx:23-44`),
     * or null for an empty one. It is a row, so it covers none and shows only at the real top. With
     * older pages left, a list whose rows [fits] the screen offers "Load more" (v2 G3): it can never
     * reach the top by scrolling, so [shouldLoadOlder] never fires, and neither does it at the live
     * edge. Else the page loads as the reader gets there. A chat that never outgrew the screen
     * ([outgrown]) needs no start line: its first message is the start.
     */
    fun olderRow(history: OlderHistory, fits: Boolean, atLiveEdge: Boolean, outgrown: Boolean): OlderRow? = when (history.phase) {
        OlderHistoryPhase.Loading -> OlderRow.Loading
        OlderHistoryPhase.Error -> OlderRow.Error
        OlderHistoryPhase.Idle -> when {
            history.atHead -> if (outgrown) OlderRow.StartOfChat else null
            fits || atLiveEdge -> OlderRow.LoadMore
            else -> OlderRow.Loading
        }
    }

    /** The jump pill's words (v2 G3 `.jump`): "3 new messages", or "Latest" with nothing unread. */
    fun jumpText(unread: Int): String = when (unread) {
        0 -> "Latest"
        1 -> "1 new message"
        else -> "${badge(unread)} new messages"
    }
}

internal enum class OlderRow { Loading, Error, StartOfChat, LoadMore }

/** Further than any row is high. The list stops at its end; half, for it adds its own height to it. */
private const val PAST_THE_END = Int.MAX_VALUE / 2

/**
 * Brings the end of the last row into view with the next measure, so before the next frame: no animation, for following a
 * stream. A `scrollBy` measures at once, which is an error for a caller that something woke while the page is laid out.
 */
internal fun LazyListState.requestEnd() {
    if (canScrollForward) requestScrollToItem(layoutInfo.totalItemsCount - 1, PAST_THE_END)
}
