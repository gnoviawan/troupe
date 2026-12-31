package dev.usetroupe.android.feature.projects.shell

import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.design.commandToRead
import dev.usetroupe.android.core.design.isOddSpace
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatAskKind
import dev.usetroupe.android.core.model.ChatLastMessage
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.platform.Locale
import dev.usetroupe.android.core.model.platform.clockTime
import dev.usetroupe.android.core.model.platform.defaultLocale
import dev.usetroupe.android.core.model.platform.formatted
import dev.usetroupe.android.core.model.platform.localTime
import kotlin.text.unicode.CodePoint
import kotlin.text.unicode.ExperimentalUnicodeApi
import kotlin.text.unicode.asCodePointSequence
import kotlin.text.unicode.category
import kotlinx.datetime.DateTimeUnit
import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.TimeZone
import kotlinx.datetime.minus

/**
 * Lays out Home: who waits for the user, who works, then the rest by the day of their last
 * activity or by project. Chats without a project that are not quick chats show only under All.
 */
object HomeModel {
    /** [before] is the order of the last layout: the chat on the card stays there while it waits, and the working ones keep their places. */
    fun build(input: HomeInput, before: HomeOrder = HomeOrder(), zone: TimeZone = TimeZone.currentSystemDefault(), locale: Locale = defaultLocale()): HomeUi {
        val all = input.chats
        if (all.isEmpty()) {
            return HomeUi(
                when {
                    input.loaded -> HomeBody.FirstDay(input.computer, hasProject = input.projects.any { it.isCurrent })
                    input.away -> HomeBody.Away(input.computer)
                    else -> HomeBody.Loading
                },
            )
        }
        val matching = all.filter { it.matches(input.filter) }.map { Now(it, input) }
        val chats = matching.filterNot { it.chat.archived }
        if (chats.isEmpty()) return HomeUi(HomeBody.Empty(emptyTitle(input.filter, input.projects)))

        // A pinned chat leads its group.
        val newest = compareByDescending<Now> { it.chat.pinned }.thenByDescending { it.chat.updatedAt }
        val asking = chats.filter { it.status == RowStatus.NeedsYou }.sortedWith(newest)
        val lead = asking.firstOrNull { it.chat.id == before.lead } ?: asking.firstOrNull()
        val failed = chats.filter { it.status == RowStatus.Failed && it.chat.unread }.sortedWith(newest)
        val waiting = listOfNotNull(lead) + (asking - setOfNotNull(lead)) + failed
        val places = before.working.withIndex().associate { (place, id) -> id to place }
        // With the archived ones: Undo brings a chat back to the place it had.
        val everyWorking = matching.filter { it.status == RowStatus.Working }
            .sortedWith(compareByDescending<Now> { it.chat.pinned }.thenBy { places[it.chat.id] ?: -1 }.then(newest))
        val working = everyWorking.filterNot { it.chat.archived }
        val rest = (chats - waiting.toSet() - working.toSet()).sortedWith(newest)

        val today = localTime(input.nowMs, zone).date
        val showPlace = input.filter !is ChatFilter.Project
        val focus = input.view == HomeView.Focus
        fun row(now: Now) = chatRow(now.chat, showPlace, input.nowMs, zone, locale).copy(status = now.status, note = now.note())
        fun chat(now: Now): HomeChatUi {
            val ask = now.ask.takeIf { (now === lead || focus) && now.status == RowStatus.NeedsYou && !input.away }
            return HomeChatUi(
                row = if (ask != null) row(now).copy(note = wants(ask)) else row(now),
                card = ask?.let { card(it, now.answer, input) } ?: CardToCome.takeIf { input.detailsComing && (now === lead || focus) && now.status == RowStatus.NeedsYou && !input.away },
                answered = now.answer is HomeAnswer.Settled,
            )
        }
        fun group(kind: HomeGroupKind, of: List<Now>, count: Int? = null) = HomeGroup(kind, of.map(::chat), count).takeIf { of.isNotEmpty() }
        val byDay = rest.groupBy { now ->
            val day = localTime(now.chat.updatedAt, zone).date
            when {
                // Later than today: the computer's clock is ahead, or midnight just passed.
                day >= today -> HomeGroupKind.Today
                day == today.minus(1, DateTimeUnit.DAY) -> HomeGroupKind.Yesterday
                else -> HomeGroupKind.Earlier
            }
        }
        val days = listOf(HomeGroupKind.Today, HomeGroupKind.Yesterday, HomeGroupKind.Earlier).mapNotNull { group(it, byDay[it].orEmpty()) }
        val body = when {
            focus -> HomeBody.Focus(input.filter, (waiting + working).map(::chat), days)
            // One project is a list by itself.
            input.view == HomeView.ByProject && input.filter == ChatFilter.All ->
                HomeBody.Projects(byProject((waiting + working + rest.sortedByDescending { it.chat.unread }).sortedByDescending { it.chat.pinned }, input, ::row))
            else -> HomeBody.Inbox(
                input.filter,
                listOfNotNull(group(HomeGroupKind.NeedsYou, waiting, waiting.size.takeIf { it > 1 }), group(HomeGroupKind.Working, working)) + days,
            )
        }
        return HomeUi(body, HomeOrder(lead?.chat?.id, everyWorking.map { it.chat.id }))
    }

    /** The projects in the order of the header's sheet, then the quick chats, then what has no project any more. */
    private fun byProject(chats: List<Now>, input: HomeInput, row: (Now) -> ChatRowUi): List<ProjectGroup> {
        val known = input.projects.associateBy { it.id }
        val byPlace = chats.groupBy { now ->
            val chat = now.chat
            when {
                chat.quick -> ChatFilter.Quick
                !chat.legacy && chat.projectId in known -> ChatFilter.Project(chat.projectId!!)
                else -> null
            }
        }
        return (input.projects.map { ChatFilter.Project(it.id) } + listOf(ChatFilter.Quick, null)).mapNotNull { filter ->
            val project = (filter as? ChatFilter.Project)?.let { known[it.id] }
            byPlace[filter]?.let { of ->
                ProjectGroup(
                    key = project?.let { "project ${it.id}" } ?: "$filter",
                    name = project?.name ?: if (filter == ChatFilter.Quick) ShellTitles.QUICK_CHATS else HomeChat.NO_PROJECT,
                    filter = filter.takeUnless { project?.archived == true },
                    chats = of.map(row),
                    changes = project?.let { input.changes[it.id] },
                    takesTasks = if (project != null) project.hasPath && !project.archived else filter == ChatFilter.Quick,
                )
            }
        }
    }

    /** [chat] with what the computer said about it last and what the user just answered. */
    private class Now(val chat: HomeChat, input: HomeInput) {
        private val detail = input.details[chat.id]
        private val away = input.away
        private val asked = detail?.ask
        val answer: HomeAnswer? = input.answers[chat.id]?.takeIf { given ->
            given is HomeAnswer.Told || asked == null || asked.requestId == given.ask.requestId
        }
        val ask: ChatAsk? = if (answer is HomeAnswer.Told) answer.ask else asked
        val status: RowStatus = when {
            answer is HomeAnswer.Told -> RowStatus.NeedsYou
            answer is HomeAnswer.Settled && chat.status == RowStatus.NeedsYou -> RowStatus.Working
            chat.status == RowStatus.NeedsYou || (ask != null && answer !is HomeAnswer.Settled) -> RowStatus.NeedsYou
            // It may have ended since; the dot and the days are still true.
            away && chat.status == RowStatus.Working -> RowStatus.Idle
            chat.status == RowStatus.Idle && detail?.failure != null -> RowStatus.Failed
            else -> chat.status
        }

        fun note(): String? = when (status) {
            RowStatus.NeedsYou -> ask?.let { if (it.kind == ChatAskKind.Question) it.text ?: wants(it) else wants(it) }
            RowStatus.Working -> detail?.step?.text?.let(::plain)
            RowStatus.Failed -> detail?.failure?.text
            RowStatus.Idle -> detail?.last?.let { said(it, chat.unread) }
        }?.ifBlank { null }
    }

    private val CardToCome = AskCardUi(requestId = "", button = CardButton.Open("Review it"), coming = true)

    private fun card(ask: ChatAsk, answer: HomeAnswer?, input: HomeInput): AskCardUi {
        val command = ask.text?.takeIf { ask.kind == ChatAskKind.Permission && ask.tool == ToolKind.Execute }?.let(::ended)?.ifBlank { null }
        val answerable = input.canAnswer && (answer as? HomeAnswer.Failed)?.answerable != false
        val allow = ask.allowOption
        return AskCardUi(
            requestId = ask.requestId,
            command = command?.let(::commandToRead),
            text = ask.text?.takeIf { command == null }?.ifBlank { null },
            button = when {
                (ask.kind == ChatAskKind.Question || ask.kind == ChatAskKind.Form) && answerable && showsAll(ask) -> CardButton.Open("Answer")
                command != null && answerable && allow != null && fitsOnCard(ask) ->
                    CardButton.Allow(if (allow.kind == PermissionOptionKind.AllowOnce) "Allow once" else allow.name)
                command != null && !ask.cut && command.lines().size > 1 -> CardButton.Open("Review ${command.lines().size} lines")
                else -> CardButton.Open("Review it")
            },
            canReject = ask.kind == ChatAskKind.Permission && answerable,
            said = (answer as? HomeAnswer.Told)?.said,
            problem = (answer as? HomeAnswer.Failed)?.problem,
        )
    }

    /**
     * Whether the card shows everything [ask] would run, so that it may offer Allow. The host can cut a
     * command, mask a secret and what follows it (`curl -H "Cookie: [redacted]`, with `cut: false`), or
     * send no text at all; and a character that does not show can hide a part. Then only the chat may ask.
     */
    @OptIn(ExperimentalUnicodeApi::class)
    fun fitsOnCard(ask: ChatAsk): Boolean {
        val command = ended(ask.text.orEmpty())
        return showsAll(ask) && command.length <= CARD_CHARS && command.lines().size <= CARD_LINES && command.asCodePointSequence().none(::hides)
    }

    /** [command] without the spaces and new lines after it. An odd space there stays: it is a part of the last word. */
    private fun ended(command: String): String = command.trimEnd(' ', '\t', '\r', '\n')

    /**
     * Whether [point] does not show, or turns the direction of the text. The rule of the host's `hides`
     * (`chat_details.rs`): `\p{C}`, `\p{Zl}`, `\p{Zp}` and `\p{Default_Ignorable_Code_Point}`, but for a new line and a tab.
     * Here also what only looks like a space.
     */
    @OptIn(ExperimentalUnicodeApi::class)
    private fun hides(point: CodePoint): Boolean = point.code != '\n'.code && point.code != '\t'.code &&
        (point.category in HIDDEN_TYPES || IGNORABLE.any { point.code in it } || isOddSpace(point.code))

    /** The host gave us the whole text. */
    private fun showsAll(ask: ChatAsk): Boolean = !ask.cut && !ask.text.isNullOrBlank() && MASKED !in ask.text.orEmpty()

    private fun wants(ask: ChatAsk): String = when (ask.kind) {
        ChatAskKind.Question -> "Has a question"
        ChatAskKind.Form -> "Has a form to fill in"
        ChatAskKind.Install -> "Wants to add a connector"
        else -> when (ask.tool) {
            ToolKind.Execute -> "Wants to run a command"
            ToolKind.Edit -> "Wants to edit a file"
            ToolKind.Delete -> "Wants to delete a file"
            ToolKind.Move -> "Wants to move a file"
            ToolKind.Read -> "Wants to read a file"
            ToolKind.Fetch -> "Wants to open a page"
            else -> "Wants to use a tool"
        }
    }

    private fun said(last: ChatLastMessage, unread: Boolean): String? {
        val files = last.files?.takeIf { it > 0 }?.let { if (it == 1) "1 file changed" else "$it files changed" }
        return if (unread && files != null) "Done, $files" else last.text?.let(::plain)?.ifBlank { null } ?: files
    }

    /** One line of Markdown as it reads. */
    private fun plain(line: String): String = line
        .replace(LINK, "$1")
        .replace(LINE_START, "")
        .replace(MARKS, "")
        .trim()

    private fun HomeChat.matches(filter: ChatFilter): Boolean = when (filter) {
        ChatFilter.All -> true
        ChatFilter.Quick -> quick
        is ChatFilter.Project -> !quick && !legacy && projectId == filter.id
    }

    private fun emptyTitle(filter: ChatFilter, projects: List<ProjectEntry>): String = when (filter) {
        ChatFilter.All -> "No chats yet"
        ChatFilter.Quick -> "No quick chats yet"
        is ChatFilter.Project -> "No chats in ${projects.firstOrNull { it.id == filter.id }?.name ?: "this project"} yet"
    }

    private val HIDDEN_TYPES = setOf(
        CharCategory.CONTROL,
        CharCategory.FORMAT,
        CharCategory.SURROGATE,
        CharCategory.PRIVATE_USE,
        CharCategory.UNASSIGNED,
        CharCategory.LINE_SEPARATOR,
        CharCategory.PARAGRAPH_SEPARATOR,
    )

    /** `Default_Ignorable_Code_Point` where the type of the character is a letter or a mark. */
    private val IGNORABLE = listOf(
        0x034F..0x034F,
        0x115F..0x1160,
        0x17B4..0x17B5,
        0x180B..0x180F,
        0x3164..0x3164,
        0xFE00..0xFE0F,
        0xFFA0..0xFFA0,
        0xE0000..0xE0FFF,
    )
    private const val CARD_LINES = 2
    private const val CARD_CHARS = 70

    /** What the host writes over a credential (`chat_details`). */
    private const val MASKED = "[redacted]"
    private val LINK = Regex("""!?\[([^\]]*)]\([^)]*\)""")
    private val LINE_START = Regex("""^\s*(#{1,6}|[-*+>]|\d+[.)])\s+""")
    private val MARKS = Regex("""\*\*|__|`+|(?<!\w)[*_](?=\S)|(?<=\S)[*_](?!\w)""")
}

/** Finds chats by title, agent, branch, model or project: every word of the query has to be in there somewhere. */
object SearchModel {
    fun build(
        chats: List<HomeChat>,
        query: String,
        filter: SearchFilter?,
        nowMs: Long,
        zone: TimeZone = TimeZone.currentSystemDefault(),
        locale: Locale = defaultLocale(),
    ): List<ChatRowUi> {
        val words = query.split(' ').filter { it.isNotBlank() }
        return chats
            .filter { it.passes(filter) && it.has(words) }
            .sortedByDescending { it.updatedAt }
            .map { chatRow(it, showPlace = true, nowMs, zone, locale) }
    }

    private fun HomeChat.passes(filter: SearchFilter?): Boolean = archived == (filter == SearchFilter.Archived) && when (filter) {
        SearchFilter.NeedsYou -> waits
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

private fun chatRow(chat: HomeChat, showPlace: Boolean, nowMs: Long, zone: TimeZone, locale: Locale): ChatRowUi = ChatRowUi(
    id = chat.id,
    title = chat.titleOrFallback,
    status = chat.status,
    unread = chat.unread,
    pinned = chat.pinned,
    place = if (showPlace) chat.placeLabel else null,
    branch = chat.branch,
    // Under the heading "Yesterday" the hour says more. By project and in the search the design has the hour too.
    time = rowTime(chat.updatedAt, nowMs, zone, locale, yesterday = { it.clockTime(PhoneClock.hours24.value, locale) }).ifEmpty { null },
    agentName = chat.agentName,
    agentLogo = chat.agentLogo,
)

/**
 * The time of a row in every list: `now` under a minute, `5m`, `2h` today, `Yesterday`, the weekday within a week,
 * then `20 Dec`, with the year when it is not this one. Nothing for a missing stamp.
 */
fun rowTime(
    at: Long,
    now: Long,
    zone: TimeZone = TimeZone.currentSystemDefault(),
    locale: Locale = defaultLocale(),
    yesterday: (LocalDateTime) -> String = { "Yesterday" },
): String {
    if (at <= 0L) return ""
    val minutes = (now - at).coerceAtLeast(0L) / 60_000L
    val time = localTime(at, zone)
    val today = localTime(now, zone).date
    val date = time.date
    return when {
        minutes < 1 -> "now"
        minutes < 60 -> "${minutes}m"
        date == today -> "${minutes / 60}h"
        date == today.minus(1, DateTimeUnit.DAY) -> yesterday(time)
        date > today.minus(7, DateTimeUnit.DAY) -> time.formatted("EEE", locale)
        date.year == today.year -> time.formatted("d MMM", locale)
        else -> time.formatted("d MMM yyyy", locale)
    }
}
