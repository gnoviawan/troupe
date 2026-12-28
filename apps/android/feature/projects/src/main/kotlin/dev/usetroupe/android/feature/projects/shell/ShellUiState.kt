package dev.usetroupe.android.feature.projects.shell

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.design.AgentLogoSpec
import java.util.Locale

/*
 * The phone shell's state: the four tabs, Home (one chat list across projects), the sheet behind
 * the header, search and the chat actions. Plain immutable data, no Flows. The app's
 * ShellViewModel maps the session layer onto these types. What Home lists is [HomeUi]; it and
 * [SearchUi] are pure so tests and screenshots are deterministic.
 */

/** The bottom tab bar, in order. Each tab keeps its own back stack. */
enum class Tab(val label: String) {
    Chats("Chats"),
    Terminal("Terminal"),
    Files("Files"),
    GitHub("GitHub"),
}

/** A project as the shell shows it. */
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

/** What a chat is in the middle of. Closed or deleted now, its next agent would run for no chat. */
enum class ChatHold(val words: String) {
    Moving("This chat is moving to another account."),
    Restarting("This chat is restarting."),
}

/** Lines added and removed. */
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
    val pinned: Boolean = false,
    /** The chat on screen. */
    val open: Boolean = false,
    /** The branch of the chat's own worktree. */
    val branch: String? = null,
    val model: String? = null,
    /** Out of Home and its counts; search shows it under its own filter. */
    val archived: Boolean = false,
    val canRename: Boolean = true,
    val canDelete: Boolean = true,
    /** Why it cannot be closed or deleted now. */
    val hold: ChatHold? = null,
) {
    val titleOrFallback: String get() = title.ifBlank { ShellTitles.AGENT_CHAT }

    /** Where the chat lives, as a row's meta line says it. */
    val placeLabel: String
        get() = when {
            quick -> ShellTitles.QUICK_CHAT
            legacy || projectName == null -> NO_PROJECT
            else -> projectName
        }

    /** It stands still until the user does something: a request, or a failure nobody read. */
    val waits: Boolean get() = status == RowStatus.NeedsYou || (status == RowStatus.Failed && unread)

    companion object {
        const val NO_PROJECT: String = "No project"
    }
}

/** What [ChatRow] draws: a chat on Home and in search, and a subagent of a chat. */
@Immutable
data class ChatRowUi(
    val id: String,
    val title: String,
    val status: RowStatus = RowStatus.Idle,
    val unread: Boolean = false,
    val pinned: Boolean = false,
    /** The start of the second line; null where the page already says it. */
    val place: String? = null,
    /** What it asks or does, why it failed, what it last said. Without it the row says the state in a word. */
    val note: String? = null,
    /** Shown while there is no [note]. */
    val branch: String? = null,
    /** `now`, `5m`, `2h`, `14:20`, `Tue` or `20 Dec`. */
    val time: String? = null,
    /** Shown where a list mixes agents and asks for it. */
    val agentName: String? = null,
    val agentLogo: AgentLogoSpec? = null,
) {
    /** TalkBack's one sentence for the row, title first (Maestro flows match on the prefix). */
    val label: String
        get() = listOfNotNull(title, statusWord(status), "unread".takeIf { unread }, "pinned".takeIf { pinned }, place, note ?: branch, time)
            .joinToString(", ")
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

    /**
     * What there is to do with a chat, from its held row or the dots in the chat ([chatMenuItems]).
     * [live] has an agent to stop, [more] shows the rarer rows, [renameDraft] is there while it is renamed.
     */
    data class ChatMenu(
        val chatId: String,
        val title: String,
        val live: Boolean = false,
        val more: Boolean = false,
        val renameDraft: String? = null,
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
    /** Chats that wait for the user ([HomeChat.waits]), other than the one on screen: the amber count on Chats. */
    val attentionCount: Int = 0,
    /** The one of them the chat's header goes to. */
    val nextWaiting: String? = null,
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
    /** The chat list is known, from the computer or from what this phone kept. */
    val loaded: Boolean = false,
    val filter: ChatFilter = ChatFilter.All,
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
    /** Pin and Archive work here: this phone may write, and the computer has the layout they are kept in. */
    val canPlace: Boolean = false,
) {
    /** The listed chat [id], also by the id the one on screen had before it switched agents. */
    fun chat(id: String): HomeChat? = chats.firstOrNull { it.id == id } ?: chats.firstOrNull { it.open && id == chatOnScreen }

    /** The chat on screen once the computer lists it. A new one has no menu until then: what its rows do needs the computer's own chat. */
    val listedOnScreen: HomeChat? get() = chatOnScreen?.let(::chat)
}
