package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.lazy.LazyListLayoutInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.gestures.scrollBy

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
     * Every row is laid out and together they fit the viewport below the list's own [baseTopPx]
     * padding: the list cannot scroll for its content, so it can never reach its top by scrolling.
     * Space the "Load more" pill adds on top is left out, so showing it does not change the answer.
     */
    fun contentFits(info: LazyListLayoutInfo, baseTopPx: Int): Boolean {
        val visible = info.visibleItemsInfo
        if (visible.size < info.totalItemsCount) return false
        if (visible.isEmpty()) return true
        val extent = visible.last().offset + visible.last().size - visible.first().offset
        return extent <= info.viewportSize.height - baseTopPx - info.afterContentPadding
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
     * Fetch older history when the first row is on screen, the list scrolls, the reader is not
     * pinned, the head is not loaded and no page is in flight (`ChatMessageList.tsx:308-327`).
     */
    fun shouldLoadOlder(firstVisibleIndex: Int, scrollable: Boolean, pinned: Boolean, history: OlderHistory): Boolean =
        firstVisibleIndex == 0 && scrollable && !pinned && !history.atHead && history.phase == OlderHistoryPhase.Idle

    /**
     * What the older-history banner shows (`OlderHistoryBanner.tsx:23-44`), or null. With older
     * pages left, a list whose rows [fits] the screen offers "Load more" (v2 G3): it can never
     * reach the top by scrolling, so [shouldLoadOlder] never fires. A longer list loads at the top
     * by itself, and draws no pill over the rows a swipe there must scroll.
     */
    fun banner(history: OlderHistory, atLiveEdge: Boolean, fits: Boolean = false): OlderBanner? = when (history.phase) {
        OlderHistoryPhase.Loading -> OlderBanner.Loading
        OlderHistoryPhase.Error -> OlderBanner.Error
        OlderHistoryPhase.Idle -> when {
            history.atHead -> if (!atLiveEdge) OlderBanner.StartOfChat else null
            fits -> OlderBanner.LoadMore
            else -> null
        }
    }

    /** The jump pill's words (v2 G3 `.jump`): "3 new messages", or "Latest" with nothing unread. */
    fun jumpText(unread: Int): String = when (unread) {
        0 -> "Latest"
        1 -> "1 new message"
        else -> "${badge(unread)} new messages"
    }
}

internal enum class OlderBanner { Loading, Error, StartOfChat, LoadMore }

/** Brings the end of the last row into view: no animation, for following a stream. */
internal suspend fun LazyListState.scrollToEnd() {
    val last = layoutInfo.totalItemsCount - 1
    if (last < 0) return
    if (layoutInfo.visibleItemsInfo.none { it.index == last }) scrollToItem(last)
    val distance = TranscriptFollow.distanceFromEnd(layoutInfo)
    if (distance in 1 until Int.MAX_VALUE) scrollBy(distance.toFloat())
}
