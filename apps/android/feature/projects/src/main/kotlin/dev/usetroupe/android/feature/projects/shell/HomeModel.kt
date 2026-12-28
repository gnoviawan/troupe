package dev.usetroupe.android.feature.projects.shell

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

/**
 * Lays out Home from the chat list: Needs you first, then Working, then the rest by the day of
 * their last activity. Each group is newest first. The chips filter by project; legacy chats (no
 * project, not quick) show only under All.
 */
object HomeModel {
    fun build(
        chats: List<HomeChat>,
        projects: List<ProjectEntry>,
        filter: ChatFilter,
        loaded: Boolean,
        nowMs: Long,
        zone: ZoneId = ZoneId.systemDefault(),
        locale: Locale = Locale.getDefault(),
    ): HomeLists {
        if (chats.isEmpty()) return HomeLists(firstDay = loaded)
        val listed = chats.filterNot { it.archived }
        val shown = listed.filter { it.matches(filter) }
        val today = localDate(nowMs, zone)
        val buckets = LinkedHashMap<HomeSectionKind, MutableList<HomeChat>>()
        for (chat in shown.sortedByDescending { it.updatedAt }) {
            val kind = when (chat.status) {
                RowStatus.NeedsYou -> HomeSectionKind.NeedsYou
                RowStatus.Working -> HomeSectionKind.Working
                else -> when (localDate(chat.updatedAt, zone)) {
                    today -> HomeSectionKind.Today
                    today.minusDays(1) -> HomeSectionKind.Yesterday
                    else -> HomeSectionKind.Earlier
                }
            }
            buckets.getOrPut(kind) { mutableListOf() }.add(chat)
        }
        val showPlace = filter == ChatFilter.All
        val sections = HomeSectionKind.entries.mapNotNull { kind ->
            buckets[kind]?.let { list -> HomeSection(kind, list.map { row(it, showPlace, nowMs, zone, locale) }) }
        }
        return HomeLists(
            sections = sections,
            chips = chips(listed, projects, filter),
            emptyMessage = if (shown.isEmpty()) emptyMessage(filter, projects) else null,
        )
    }

    /** All, every project with a chat (or the one picked), and Quick when a quick chat exists. */
    fun chips(chats: List<HomeChat>, projects: List<ProjectEntry>, filter: ChatFilter): List<FilterChip> {
        val counts = chats.filter { !it.quick && !it.legacy }.groupingBy { it.projectId }.eachCount()
        val projectChips = projects.filter { !it.archived }.mapNotNull { project ->
            val count = counts[project.id] ?: 0
            val picked = filter == ChatFilter.Project(project.id)
            if (count == 0 && !picked) null else FilterChip(ChatFilter.Project(project.id), project.name, count, picked)
        }
        val quick = if (chats.any { it.quick } || filter == ChatFilter.Quick) {
            listOf(FilterChip(ChatFilter.Quick, QUICK, selected = filter == ChatFilter.Quick))
        } else {
            emptyList()
        }
        return listOf(FilterChip(ChatFilter.All, ALL, selected = filter == ChatFilter.All)) + projectChips + quick
    }

    fun row(chat: HomeChat, showPlace: Boolean, nowMs: Long, zone: ZoneId, locale: Locale): ChatRowUi = ChatRowUi(
        id = chat.id,
        title = chat.titleOrFallback,
        agentName = chat.agentName,
        agentLogo = chat.agentLogo,
        status = chat.status,
        unread = chat.unread,
        meta = if (showPlace) listOf(chat.placeLabel) else emptyList(),
        trailing = rowTime(chat.updatedAt, nowMs, zone, locale).ifEmpty { null },
        branch = chat.branch,
    )

    private fun HomeChat.matches(filter: ChatFilter): Boolean = when (filter) {
        ChatFilter.All -> true
        ChatFilter.Quick -> quick
        is ChatFilter.Project -> !quick && !legacy && projectId == filter.id
    }

    private fun emptyMessage(filter: ChatFilter, projects: List<ProjectEntry>): String = when (filter) {
        ChatFilter.All -> NO_CHATS
        ChatFilter.Quick -> "No quick chats yet."
        is ChatFilter.Project -> "No chats in ${projects.firstOrNull { it.id == filter.id }?.name ?: "this project"} yet."
    }

    const val ALL: String = "All"
    const val QUICK: String = "Quick"
    const val NO_CHATS: String = "No chats yet."
}

/** Finds chats by title, agent, branch, model or project: every word of the query has to be in there somewhere. */
object SearchModel {
    fun build(
        chats: List<HomeChat>,
        query: String,
        filter: SearchFilter?,
        nowMs: Long,
        zone: ZoneId = ZoneId.systemDefault(),
        locale: Locale = Locale.getDefault(),
    ): List<ChatRowUi> {
        val words = query.split(' ').filter { it.isNotBlank() }
        return chats
            .filter { it.passes(filter) && it.has(words) }
            .sortedByDescending { it.updatedAt }
            .map { HomeModel.row(it, showPlace = true, nowMs, zone, locale) }
    }

    private fun HomeChat.passes(filter: SearchFilter?): Boolean = archived == (filter == SearchFilter.Archived) && when (filter) {
        SearchFilter.NeedsYou -> status == RowStatus.NeedsYou
        SearchFilter.Working -> status == RowStatus.Working
        SearchFilter.Unread -> unread
        SearchFilter.Archived, null -> true
    }

    private fun HomeChat.has(words: List<String>): Boolean {
        if (words.isEmpty()) return true
        val said = listOfNotNull(titleOrFallback, agentName, branch, model, projectName).joinToString("\n")
        return words.all { said.contains(it, ignoreCase = true) }
    }
}

/**
 * A row's trailing time: `now` under a minute, `5m` under an hour, today's clock, `Yesterday`,
 * `MMM d` this year, `MMM d, yyyy` before. Nothing for a missing stamp.
 */
fun rowTime(at: Long, now: Long, zone: ZoneId = ZoneId.systemDefault(), locale: Locale = Locale.getDefault()): String {
    if (at <= 0L) return ""
    val ageMs = now - at
    if (ageMs in 0L until 60_000L) return "now"
    if (ageMs in 60_000L until 3_600_000L) return "${ageMs / 60_000L}m"
    val time = Instant.ofEpochMilli(at).atZone(zone)
    val today = localDate(now, zone)
    val date = time.toLocalDate()
    return when {
        date == today -> DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale).format(time)
        date == today.minusDays(1) -> "Yesterday"
        date.year == today.year -> DateTimeFormatter.ofPattern("MMM d", locale).format(time)
        else -> DateTimeFormatter.ofPattern("MMM d, yyyy", locale).format(time)
    }
}

private fun localDate(at: Long, zone: ZoneId) = Instant.ofEpochMilli(at).atZone(zone).toLocalDate()
