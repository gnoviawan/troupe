package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState

/*
 * The live strip above the composer and the Work sheet it opens (Chat UI v2 flows C and F). Plain
 * Kotlin with no Compose types: the iOS wave moves this file into shared code.
 */

/** The Work sheet's tabs, left to right (v2 `F1`, `F5`). The plan docks above the composer instead. */
enum class WorkTab(val title: String) { Changes("Changes"), Subagents("Subagents"), Background("Background") }

/** What the strip's left side says about the turn. */
sealed interface StripStatus {
    data object Idle : StripStatus

    /**
     * A muted spinner and a short word ("Running tests"), running since [sinceMs]. [short] stands in
     * when [text] does not fit beside the segments, so the word never ends in "…".
     */
    data class Working(val text: String, val sinceMs: Long? = null, val short: String? = null) : StripStatus

    /** A destructive dot and the step that failed ("bun run lint failed"). */
    data class Failed(val text: String) : StripStatus
}

/** "Plan 2 of 5": [step] is the one in progress, else the count of settled entries. */
data class PlanProgress(val step: Int, val total: Int, val done: Int)

data class ChangesCount(val files: Int, val added: Int, val removed: Int, val unseen: Boolean)

/** A segment's count and whether something in it still runs (its spinner mark). */
data class SegmentCount(val count: Int, val running: Boolean)

/**
 * The live strip (v2 `C1`, `F3`): a spinner, a short word and its time on the left; Subagents,
 * Background and Changes segments on the right, each a mark and a count. Idle, the word and the
 * spinner go and the segments stay, so the Work sheet is still one tap away after the turn; with
 * nothing to count the strip is gone.
 */
data class LiveStrip(
    val status: StripStatus = StripStatus.Idle,
    val changes: ChangesCount? = null,
    val subagents: SegmentCount? = null,
    val background: SegmentCount? = null,
    /** On a subagent's screen: the parent chat the Parent segment goes back to. */
    val parent: String? = null,
) {
    val visible: Boolean
        get() = status != StripStatus.Idle || changes != null || subagents != null || background != null || parent != null

    /** The left side's word: the live or failed step, else what still runs after the turn. */
    val statusText: String?
        get() = when (status) {
            is StripStatus.Working -> status.text
            is StripStatus.Failed -> status.text
            StripStatus.Idle -> when {
                subagents?.running == true -> STRIP_WORD_SUBAGENTS
                background?.running == true -> STRIP_WORD_BACKGROUND
                else -> null
            }
        }

    /** The word to show when [statusText] does not fit: the segments already say what works. */
    val shortStatusText: String?
        get() = when (status) {
            is StripStatus.Working -> status.short
            is StripStatus.Failed -> null
            StripStatus.Idle -> if (subagents?.running == true) STRIP_WORD_WAITING else null
        }

    /** One TalkBack sentence for the whole strip. */
    val label: String
        get() = listOfNotNull(
            statusText,
            subagents?.let { plural(it.count, "subagent") + if (it.running) ", running" else "" },
            background?.let { plural(it.count, "background command") + if (it.running) ", running" else "" },
            changes?.let { plural(it.files, "changed file") + if (it.unseen) ", new" else "" },
        ).joinToString(". ")
}

/** The idle strip's words: short, so the strip never cuts them ("1 command …"). */
const val STRIP_WORD_SUBAGENTS = "Subagents working"
const val STRIP_WORD_BACKGROUND = "In background"

/** The short word while only subagents work: their segment spins beside it. */
const val STRIP_WORD_WAITING = "Waiting"

fun planProgress(entries: List<PlanItem>): PlanProgress? {
    if (entries.isEmpty()) return null
    val done = entries.count { it.status == PlanStatus.Completed || it.status == PlanStatus.Cancelled }
    val active = entries.indexOfFirst { it.status == PlanStatus.InProgress }
    return PlanProgress(step = if (active >= 0) active + 1 else done, total = entries.size, done = done)
}

/** The strip for one chat screen; [parent] is set only on a subagent's screen. */
fun liveStrip(
    status: StripStatus,
    changes: ChangesUiState,
    subagents: List<SubagentRowState>,
    background: List<BackgroundCommand>,
    parent: String? = null,
): LiveStrip {
    val files = if (changes.hidden) emptyList() else changes.files
    return LiveStrip(
        status = status,
        changes = files.takeIf { it.isNotEmpty() }?.let { list ->
            ChangesCount(list.size, list.sumOf { it.added }, list.sumOf { it.removed }, unseen = list.any { it.unseen })
        },
        subagents = subagents.takeIf { it.isNotEmpty() }?.let { rows ->
            SegmentCount(rows.size, running = rows.any { it.status == SubagentStatus.Running })
        },
        background = background.takeIf { it.isNotEmpty() }?.let { commands ->
            SegmentCount(commands.size, running = commands.any { it.state == BackgroundCommandState.Running })
        },
        parent = parent,
    )
}

/** The tabs a chat offers: a quick chat has no Changes. */
fun workTabs(changesHidden: Boolean): List<WorkTab> =
    if (changesHidden) WorkTab.entries - WorkTab.Changes else WorkTab.entries

/** The muted count next to a tab's title ("Changes 3"); null draws none. */
fun ChatWorkUiState.tabCount(tab: WorkTab): Int? = when (tab) {
    WorkTab.Changes -> changes.files.size
    WorkTab.Subagents -> subagents.size
    WorkTab.Background -> background.size
}.takeIf { it > 0 }

/** What a strip tap asks for. Parent is navigation, so the sheet never sees it. */
enum class StripTap { Status, Changes, Subagents, Background }

/** Whether the Work sheet is up, and on which tab. */
data class WorkSheet(val open: Boolean = false, val tab: WorkTab = WorkTab.Changes) {
    fun close(): WorkSheet = copy(open = false)

    fun select(tab: WorkTab): WorkSheet = copy(tab = tab)

    /** Opens on [tab], or the first tab the chat has. */
    fun openOn(tab: WorkTab, tabs: List<WorkTab>): WorkSheet = WorkSheet(open = true, tab = if (tab in tabs) tab else tabs.first())

    /**
     * A segment opens its own tab. The status opens the tab that explains it: running subagents,
     * then running commands, then the changes so far.
     */
    fun onTap(tap: StripTap, strip: LiveStrip, tabs: List<WorkTab>): WorkSheet {
        val wanted = when (tap) {
            StripTap.Changes -> WorkTab.Changes
            StripTap.Subagents -> WorkTab.Subagents
            StripTap.Background -> WorkTab.Background
            StripTap.Status -> when {
                strip.subagents?.running == true -> WorkTab.Subagents
                strip.background?.running == true -> WorkTab.Background
                strip.changes != null -> WorkTab.Changes
                strip.subagents != null -> WorkTab.Subagents
                else -> WorkTab.Background
            }
        }
        return openOn(wanted, tabs)
    }
}
