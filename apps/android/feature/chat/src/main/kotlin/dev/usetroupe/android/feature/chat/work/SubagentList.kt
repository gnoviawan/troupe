package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable

/** How many rows a tap on "Show 20 more" adds. */
internal const val SUBAGENTS_PER_PAGE = 20

/**
 * An open list of subagents: the order it opened with and how many rows it shows. The order stays while the list is
 * open, so no row moves under a finger when a subagent ends; new ones go to the end.
 */
internal data class SubagentPages(val order: List<String>, val limit: Int) {
    /** The rows to show, at most [limit]. */
    fun shown(rows: List<SubagentRowState>): List<SubagentRowState> {
        val places = order.withIndex().associate { (place, id) -> id to place }
        return rows.sortedBy { places[it.toolCallId] ?: Int.MAX_VALUE }.take(limit)
    }

    fun more(): SubagentPages = copy(limit = limit + SUBAGENTS_PER_PAGE)

    companion object {
        /** Those that need an answer first, then those that work, failed, stopped and are done. */
        fun of(rows: List<SubagentRowState>, limit: Int) = SubagentPages(
            order = rows.sortedBy { if (it.waiting) -1 else LIST_ORDER.indexOf(it.status) }.map { it.toolCallId },
            limit = limit,
        )

        private val LIST_ORDER = listOf(SubagentStatus.Running, SubagentStatus.Failed, SubagentStatus.Stopped, SubagentStatus.Done)

        val Saver = listSaver<SubagentPages, Any>(
            save = { listOf<Any>(it.limit) + it.order },
            restore = { saved -> SubagentPages(saved.drop(1).map { it as String }, saved.first() as Int) },
        )
    }
}

/** The pages of the list that starts with [key]. They outlive a visit to a subagent's page and scrolling away. */
@Composable
internal fun rememberSubagentPages(key: String, first: () -> SubagentPages): MutableState<SubagentPages> =
    rememberSaveable(key, stateSaver = SubagentPages.Saver) { mutableStateOf(first()) }

/** "Show 20 more", "Show 3 more": the button under a list that leaves [hidden] rows out. */
internal fun moreSubagents(hidden: Int): String = "Show ${minOf(hidden, SUBAGENTS_PER_PAGE)} more"
