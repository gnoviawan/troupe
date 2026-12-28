package dev.usetroupe.android.feature.chat.work

/*
 * The turn's status and the Work sheet. Plain Kotlin with no Compose types: the iOS wave moves this file into
 * shared code.
 */

/** The Work sheet's tabs, left to right (mockup `t-work`). */
enum class WorkTab(val title: String) { Changes("Changes"), Subagents("Subagents"), Background("Background") }

/** What the turn does, in a few words. */
sealed interface StripStatus {
    data object Idle : StripStatus

    /** What runs now ("Running tests"), since [sinceMs]. */
    data class Working(val text: String, val sinceMs: Long? = null) : StripStatus

    /** The step that failed ("bun run lint failed"). */
    data class Failed(val text: String) : StripStatus
}

/** [step] is the one in progress, else the count of settled entries. */
data class PlanProgress(val step: Int, val total: Int, val done: Int)

fun planProgress(entries: List<PlanItem>): PlanProgress? {
    if (entries.isEmpty()) return null
    val done = entries.count { it.status == PlanStatus.Completed || it.status == PlanStatus.Cancelled }
    val active = entries.indexOfFirst { it.status == PlanStatus.InProgress }
    return PlanProgress(step = if (active >= 0) active + 1 else done, total = entries.size, done = done)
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

/** A page of the Work sheet over its tabs. */
enum class WorkPage { Plan, Discard }

/** Whether the Work sheet is up, on which tab, and the [page] over the tabs. */
data class WorkSheet(val open: Boolean = false, val tab: WorkTab = WorkTab.Changes, val page: WorkPage? = null) {
    fun close(): WorkSheet = copy(open = false)

    fun select(tab: WorkTab): WorkSheet = copy(tab = tab)

    fun show(page: WorkPage): WorkSheet = copy(page = page)

    fun back(): WorkSheet = copy(page = null)

    /** Opens on [tab], or the first tab the chat has. */
    fun openOn(tab: WorkTab, tabs: List<WorkTab>): WorkSheet = WorkSheet(open = true, tab = if (tab in tabs) tab else tabs.first())
}
