package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState

/*
 * The live strip above the composer and the Work sheet it opens (mockup `chat-working`, `d-plan`,
 * `changes`, `d-subagents`, `d-background`). Plain Kotlin with no Compose types: the iOS wave
 * moves this file into shared code.
 */

/** The Work sheet's tabs, left to right. */
enum class WorkTab(val title: String) { Plan("Plan"), Changes("Changes"), Subagents("Subagents"), Background("Background") }

/** What the strip's left side says about the turn. */
sealed interface StripStatus {
    data object Idle : StripStatus

    /** A muted spinner and the step that runs now ("Running bun test login"), running since [sinceMs]. */
    data class Working(val text: String, val sinceMs: Long? = null) : StripStatus

    /** A destructive dot and the step that failed ("bun run lint failed"). */
    data class Failed(val text: String) : StripStatus
}

/** "Plan n/m": [step] is the one in progress, else the count of settled entries. */
data class PlanProgress(val step: Int, val total: Int, val done: Int)

data class ChangesCount(val files: Int, val added: Int, val removed: Int, val unseen: Boolean)

data class LiveStrip(
    val status: StripStatus = StripStatus.Idle,
    val plan: PlanProgress? = null,
    val changes: ChangesCount? = null,
    /** The current turn's subagents; 0 hides the segment. */
    val subagents: Int = 0,
    val subagentsRunning: Boolean = false,
    /** Commands still running in the background: the idle status says so. */
    val backgroundRunning: Int = 0,
    /** On a subagent's screen: the parent chat the Parent segment goes back to. */
    val parent: String? = null,
) {
    val visible: Boolean
        get() = status != StripStatus.Idle || plan != null || changes != null || subagents > 0 || backgroundRunning > 0 || parent != null

    /** The left side's words: the live or failed step, else the running background commands. */
    val statusText: String?
        get() = when (status) {
            is StripStatus.Working -> status.text
            is StripStatus.Failed -> status.text
            StripStatus.Idle -> backgroundHint(backgroundRunning)
        }

    /** One TalkBack sentence for the whole strip. */
    val label: String
        get() = listOfNotNull(
            statusText,
            plan?.let { "Plan step ${it.step} of ${it.total}" },
            changes?.let { "${plural(it.files, "changed file")}, ${it.added} added, ${it.removed} removed" + if (it.unseen) ", new" else "" },
            subagents.takeIf { it > 0 }?.let { plural(it, "subagent") },
        ).joinToString(". ")
}

fun planProgress(entries: List<PlanItem>): PlanProgress? {
    if (entries.isEmpty()) return null
    val done = entries.count { it.status == PlanStatus.Completed || it.status == PlanStatus.Cancelled }
    val active = entries.indexOfFirst { it.status == PlanStatus.InProgress }
    return PlanProgress(step = if (active >= 0) active + 1 else done, total = entries.size, done = done)
}

/** The strip for one chat screen; [parent] is set only on a subagent's screen. */
fun liveStrip(
    status: StripStatus,
    plan: List<PlanItem>,
    changes: ChangesUiState,
    subagents: List<SubagentRowState>,
    background: List<BackgroundCommand>,
    parent: String? = null,
): LiveStrip {
    val files = if (changes.hidden) emptyList() else changes.files
    return LiveStrip(
        status = status,
        plan = planProgress(plan),
        changes = files.takeIf { it.isNotEmpty() }?.let { list ->
            ChangesCount(list.size, list.sumOf { it.added }, list.sumOf { it.removed }, unseen = list.any { it.unseen })
        },
        subagents = subagents.size,
        subagentsRunning = subagents.any { it.status == SubagentStatus.Running },
        backgroundRunning = background.count { it.state == BackgroundCommandState.Running },
        parent = parent,
    )
}

/** The tabs a chat offers: a quick chat has no Changes. */
fun workTabs(changesHidden: Boolean): List<WorkTab> =
    if (changesHidden) WorkTab.entries - WorkTab.Changes else WorkTab.entries

/** What a strip tap asks for. Parent is navigation, so the sheet never sees it. */
enum class StripTap { Status, Plan, Changes, Subagents }

/** Whether the Work sheet is up, and on which tab. */
data class WorkSheet(val open: Boolean = false, val tab: WorkTab = WorkTab.Plan) {
    fun close(): WorkSheet = copy(open = false)

    fun select(tab: WorkTab): WorkSheet = copy(tab = tab)

    /**
     * A segment opens its own tab. The status opens the tab that explains it: Background when only
     * commands run, else the first tab with something in it.
     */
    fun onTap(tap: StripTap, strip: LiveStrip, tabs: List<WorkTab>): WorkSheet {
        val wanted = when (tap) {
            StripTap.Plan -> WorkTab.Plan
            StripTap.Changes -> WorkTab.Changes
            StripTap.Subagents -> WorkTab.Subagents
            StripTap.Status -> when {
                strip.status == StripStatus.Idle && strip.backgroundRunning > 0 -> WorkTab.Background
                strip.plan != null -> WorkTab.Plan
                strip.changes != null -> WorkTab.Changes
                strip.subagents > 0 -> WorkTab.Subagents
                else -> WorkTab.Background
            }
        }
        return WorkSheet(open = true, tab = if (wanted in tabs) wanted else tabs.first())
    }
}
