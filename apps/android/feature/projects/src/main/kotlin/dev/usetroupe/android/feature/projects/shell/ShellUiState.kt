package dev.usetroupe.android.feature.projects.shell

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.design.AgentLogoSpec
import java.util.Locale

/*
 * The phone shell's state: the four tabs, Home (one chat list across projects), the sheet behind
 * the header, search and the chat actions. Plain immutable data, no Flows. The app's
 * ShellViewModel maps the session layer onto these types; [HomeLists] and [SearchUi] are pure
 * so tests and screenshots are deterministic.
 */

/** The bottom tab bar, in order. Each tab keeps its own back stack. */
enum class Tab(val label: String) {
    Chats("Chats"),
    Terminal("Terminal"),
    Files("Files"),
    GitHub("GitHub"),
}

/** A project as the shell shows it (chips, the sheet behind the header). */
@Immutable
data class ProjectEntry(
    val id: String,
    val name: String,
    val color: ProjectColor = ProjectColor.Blue,
    val isCurrent: Boolean = false,
    /** The default project: new devices start here. */
    val isDefault: Boolean = false,
    val archived: Boolean = false,
    /** A pathless project cannot become the default one. */
    val hasPath: Boolean = true,
) {
    val letter: String get() = name.trim().take(1).uppercase(Locale.ROOT)
}

/** The nine project tints (`index.css:373-381`); never a palette primitive. */
enum class ProjectColor { Blue, Purple, Green, Yellow, Red, Cyan, Pink, Orange, Gray }

/** The picker's one status vocabulary (`shared/remote-access/status.ts:55-59`). */
enum class HostStatus { Online, Connecting, Offline, NeedsYou }

@Immutable
data class HostEntry(
    val id: String,
    val name: String,
    val status: HostStatus = HostStatus.Online,
    /** After the status word: `via Troupe Connect`, `last seen 2m`, or a refusal reason. */
    val detail: String? = null,
    /** End-to-end encrypted only: a lock beside the name. */
    val e2eeOnly: Boolean = false,
    val isActive: Boolean = false,
)

/**
 * A chat's live state, in precedence order. Status is a word plus a dot, or a spinner: needs you
 * is the warning word, working a muted spinner (never amber), failed the destructive word.
 */
enum class RowStatus { NeedsYou, Working, Failed, Idle }

/** Lines added and removed, when the row's source knows them (a subagent; not the chat list). */
@Immutable
data class DiffStat(val added: Int, val removed: Int)

/** One chat as the shell knows it, before Home or search lays it out. */
@Immutable
data class HomeChat(
    val id: String,
    val title: String,
    val projectId: String? = null,
    /** The project's name, resolved by the mapper; null for a quick or legacy chat. */
    val projectName: String? = null,
    val quick: Boolean = false,
    /** No project and not quick (`Older chats`). */
    val legacy: Boolean = false,
    val status: RowStatus = RowStatus.Idle,
    val unread: Boolean = false,
    /** Epoch millis of the last activity; 0 renders no time. */
    val updatedAt: Long = 0L,
    val agentName: String? = null,
    val agentLogo: AgentLogoSpec? = null,
    /** The chat on screen. */
    val open: Boolean = false,
    /** The branch of the chat's own worktree. */
    val branch: String? = null,
    val model: String? = null,
    /** Out of Home and its counts; search shows it under its own filter. */
    val archived: Boolean = false,
    val canRename: Boolean = true,
    val canDelete: Boolean = true,
) {
    val titleOrFallback: String get() = title.ifBlank { ShellTitles.AGENT_CHAT }

    /** Where the chat lives, as a row's meta line says it. */
    val placeLabel: String
        get() = when {
            quick -> ShellTitles.QUICK_CHAT
            legacy || projectName == null -> NO_PROJECT
            else -> projectName
        }

    companion object {
        const val NO_PROJECT: String = "No project"
    }
}

/**
 * What [ChatRow] draws. Home rows and, from U03, subagent rows share it: the subagent list fills
 * [diff] and a step line in [meta].
 */
@Immutable
data class ChatRowUi(
    val id: String,
    val title: String,
    val agentName: String? = null,
    val agentLogo: AgentLogoSpec? = null,
    val status: RowStatus = RowStatus.Idle,
    val unread: Boolean = false,
    /** Plain segments after the status word, joined with a middle dot. */
    val meta: List<String> = emptyList(),
    /** The trailing time (`now`, `5m`, `7:23 PM`, `Yesterday`), or null. */
    val trailing: String? = null,
    /** The branch of the chat's own worktree. */
    val branch: String? = null,
    val diff: DiffStat? = null,
) {
    /** TalkBack's one sentence for the row, title first (Maestro flows match on the prefix). */
    val label: String
        get() = buildList {
            add(title)
            statusWord(status)?.let(::add)
            if (unread) add("unread")
            addAll(meta)
            trailing?.let(::add)
            diff?.let { add("${it.added} added, ${it.removed} removed") }
        }.joinToString(", ")
}

/** The status word a row says, or null for an idle chat. */
fun statusWord(status: RowStatus): String? = when (status) {
    RowStatus.NeedsYou -> "Needs you"
    RowStatus.Working -> "Working"
    RowStatus.Failed -> "Failed"
    RowStatus.Idle -> null
}

/** Which chats Home lists: every project, one project, or the quick chats. */
sealed interface ChatFilter {
    data object All : ChatFilter

    data class Project(val id: String) : ChatFilter

    data object Quick : ChatFilter
}

@Immutable
data class FilterChip(
    val filter: ChatFilter,
    val label: String,
    /** The project's chat count; null on All and Quick. */
    val count: Int? = null,
    val selected: Boolean = false,
) {
    val a11yLabel: String
        get() = when {
            count == null -> label
            count == 1 -> "$label, 1 chat"
            else -> "$label, $count chats"
        }
}

/** Home's groups, in render order. Recent chats are split by the day of their last activity. */
enum class HomeSectionKind(val label: String) {
    NeedsYou("Needs you"),
    Working("Working"),
    Today("Today"),
    Yesterday("Yesterday"),
    Earlier("Earlier"),
}

@Immutable
data class HomeSection(val kind: HomeSectionKind, val rows: List<ChatRowUi>)

/** Home laid out: the sections under the chips, or the first-day welcome. */
@Immutable
data class HomeLists(
    val sections: List<HomeSection> = emptyList(),
    val chips: List<FilterChip> = emptyList(),
    /** No chat on this computer yet: the welcome and starters, no chips and no search. */
    val firstDay: Boolean = false,
    /** Chats exist but none match the filter. */
    val emptyMessage: String? = null,
)

/** How Home is laid out, picked in the sheet behind its header. */
enum class HomeView(val label: String) {
    Inbox("Inbox"),
    ByProject("By project"),
    Focus("Focus"),
}

/** Search looks at the chats of one state; [Archived] is the only way to the archived ones. */
enum class SearchFilter(val label: String) {
    NeedsYou("Needs you"),
    Working("Working"),
    Unread("Unread"),
    Archived("Archived"),
}

/** The search page: what was asked, and the chats that answer it, newest first. */
@Immutable
data class SearchUi(
    val query: String = "",
    val filter: SearchFilter? = null,
    val rows: List<ChatRowUi> = emptyList(),
    /** The chat list arrived: only then can no rows mean nothing matches. */
    val loaded: Boolean = false,
    /** Counts the times the page was opened: another one starts with a new field. */
    val opening: Int = 0,
)

/** Where a new chat from Home's composer goes: a project, or a quick chat when [projectId] is null. */
@Immutable
data class ComposerTarget(val projectId: String?, val projectName: String?) {
    val placeholder: String
        get() = if (projectName != null) "Start a task in $projectName…" else "Start a quick chat…"
}

/** One header title per screen; the chat top bar's fallbacks. */
object ShellTitles {
    const val NO_TAB = "Troupe"
    const val QUICK_CHAT = "Quick chat"
    const val NEW_CHAT = "New chat"
    const val AGENT_CHAT = "Agent Chat"
    const val ALL_CHATS = "All chats"
    const val QUICK_CHATS = "Quick chats"
}

/** The sheet in front of the shell, if any. One at a time. */
sealed interface ShellSheet {
    /**
     * What the header of [tab] opens. [actionsFor] is the long-pressed project's actions view;
     * [renameDraft] its rename view, once that is open.
     */
    data class Scope(val tab: Tab = Tab.Chats, val actionsFor: String? = null, val renameDraft: String? = null) : ShellSheet

    /** A chat's actions, from a long press on its row or the chat's ⋮. */
    data class ChatActions(
        val chatId: String,
        val title: String,
        val renaming: Boolean = false,
        val renameDraft: String = "",
        val canRename: Boolean = true,
        val canDelete: Boolean = true,
        val isOpen: Boolean = false,
        /** Opened from the chat's own ⋮: Reload this chat applies. */
        val onScreen: Boolean = false,
    ) : ShellSheet

    /** The chat on screen's header menu (v2 `J1`), from its "…". */
    data class ChatMenu(
        val chatId: String,
        val title: String,
        val canRename: Boolean = true,
        val canDelete: Boolean = true,
        val isOpen: Boolean = true,
        /** The chat belongs to a project: a terminal and the files open in it. */
        val hasProject: Boolean = false,
    ) : ShellSheet
}

/** The delete confirm sheet (v2 `J2`). */
@Immutable
data class ShellConfirm(
    val chatId: String,
    val title: String,
    val message: String,
    val confirmLabel: String = "Delete chat",
)

/** The link to the active computer as the headers say it; [since] is when it went offline. */
@Immutable
data class HostLink(val state: ScopeLink = ScopeLink.Online, val since: String? = null)

/** Everything the shell draws. [nowMs] fixes the relative times for previews and screenshots. */
@Immutable
data class ShellUiState(
    /** The chat on screen's title, for its top bar. */
    val title: String = ShellTitles.NO_TAB,
    /** Where the chat on screen runs: its project, "Quick chat" or "No project"; the branch follows it. */
    val place: String = HomeChat.NO_PROJECT,
    /** The chat on screen's agent: its logo leads the top bar's second line, its name is what TalkBack reads there. */
    val agentName: String? = null,
    val agentLogo: AgentLogoSpec? = null,
    /** Chats that need the user, other than the one on screen: the amber count on Chats. */
    val attentionCount: Int = 0,
    val canNewChat: Boolean = true,
    val chatOnScreen: String? = null,
    /** The active project: Terminal, Files and GitHub show it. */
    val project: ProjectEntry? = null,
    /** The active project's branch; null without one, or while it is not known. */
    val branch: String? = null,
    val host: HostEntry? = null,
    val link: HostLink = HostLink(),
    val projects: List<ProjectEntry> = emptyList(),
    val hosts: List<HostEntry> = emptyList(),
    val chats: List<HomeChat> = emptyList(),
    /** The chat list arrived; until then Home shows neither the list nor the first-day welcome. */
    val loaded: Boolean = false,
    val filter: ChatFilter = ChatFilter.All,
    val home: HomeLists = HomeLists(),
    val composerTarget: ComposerTarget = ComposerTarget(null, null),
    val homeView: HomeView = HomeView.Inbox,
    /** The views Home can draw; with one there is nothing to pick. */
    val homeViews: List<HomeView> = listOf(HomeView.Inbox),
    val sheet: ShellSheet? = null,
    val confirm: ShellConfirm? = null,
    val nowMs: Long = 0L,
    /** A TalkBack live-region announcement, e.g. the chat that just opened. */
    val announcement: String? = null,
    /** The toast over the shell, e.g. a rename the host refused. */
    val toast: ShellToast? = null,
    /** This phone may change things on the computer; false once the connection said view only. */
    val canWrite: Boolean = true,
)
