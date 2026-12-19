package dev.usetroupe.android.feature.projects.shell

import androidx.compose.runtime.Immutable
import java.time.Instant
import java.time.ZoneId
import java.util.Locale

/*
 * The phone shell's state (ui-spec.md, "Shell and navigation"). Plain immutable data, no Flows:
 * a later wiring unit maps the session layer onto these types and feeds [MobileShellScreen].
 *
 * Text that the PWA derives from data is derived here with pure functions so previews and tests
 * are deterministic: [ChatList.build] groups the drawer list, [formatChatCreatedTime] formats the
 * row time, [chatSubtitleLabel] builds the header subtitle's accessible name.
 */

/** A project as the shell shows it (drawer row, switcher sheet). */
@Immutable
data class ProjectEntry(
    val id: String,
    val name: String,
    /** `{branch} · Local|Worktree`, `Worktree`, or null for a non-git project. */
    val detail: String? = null,
    val color: ProjectColor = ProjectColor.Blue,
    val isCurrent: Boolean = false,
    /** The host default: new clients start here. */
    val isDefault: Boolean = false,
    val archived: Boolean = false,
    /** A pathless project cannot become the host default. */
    val hasPath: Boolean = true,
) {
    val letter: String get() = name.trim().take(1).uppercase(Locale.ROOT)
}

/** The nine project tints (`index.css:373-381`); never a palette primitive. */
enum class ProjectColor { Blue, Purple, Green, Yellow, Red, Cyan, Pink, Orange, Gray }

/** Where a host runs; the row shows a Monitor for local, a Server for remote. */
enum class HostKind { Local, Remote }

/** The picker's one status vocabulary (`shared/remote-access/status.ts:55-59`). */
enum class HostStatus { Online, Connecting, Offline, NeedsYou }

/** An optional tag beside a host name. */
enum class HostTag { ThisComputer, ThisWindow }

@Immutable
data class HostEntry(
    val id: String,
    val name: String,
    val kind: HostKind = HostKind.Remote,
    val status: HostStatus = HostStatus.Online,
    /** End-to-end encrypted only: a 10dp lock beside the name. */
    val e2eeOnly: Boolean = false,
    val tag: HostTag? = null,
    val isActive: Boolean = false,
)

/** A chat row's live state (`components/sidebar/project-chat-row.tsx:93-115`). */
enum class ChatStatus { Idle, Running, NeedsYou, Unread, Failed }

@Immutable
data class ChatEntry(
    val id: String,
    val title: String,
    /** Epoch millis; 0 renders no time. Grouped and formatted by [ChatList] and [formatChatCreatedTime]. */
    val createdAt: Long,
    val status: ChatStatus = ChatStatus.Idle,
    /** An open chat tab: it groups under `Active` and can be closed. */
    val open: Boolean = false,
    /** A quick chat: it groups under `Quick chats`. */
    val quick: Boolean = false,
    /** A legacy chat with no project (`Older chats`). */
    val legacy: Boolean = false,
    val active: Boolean = false,
    /** The parent or automation that started it, under the title when present. */
    val startedByLabel: String? = null,
    val canRename: Boolean = true,
    val canDelete: Boolean = true,
) {
    val titleOrFallback: String get() = title.ifBlank { "Agent Chat" }
}

/** The drawer's list groups, in render order (`lib/acp-history-persistence.ts:455-480`). */
enum class ChatGroup(val label: String) {
    Active("Active"),
    Today("Today"),
    Yesterday("Yesterday"),
    Earlier("Earlier"),
    QuickChats("Quick chats"),
    OlderChats("Older chats"),
}

@Immutable
data class ChatSection(val group: ChatGroup, val chats: List<ChatEntry>)

@Immutable
data class ChatListModel(
    val sections: List<ChatSection>,
    /** Centred message when the list is empty, else null. */
    val emptyMessage: String?,
    /** The Quick chats heading (with its +) stays visible with no quick chats, unless searching. */
    val showQuickChatsHeading: Boolean,
)

/** Grouping and searching of the drawer's chat list. Pure; the UI only renders the result. */
object ChatList {
    const val EMPTY: String = "No chats yet. Start one with the New chat button."
    const val NO_MATCH: String = "No chats match this search."

    fun build(chats: List<ChatEntry>, query: String, nowMs: Long, zone: ZoneId = ZoneId.systemDefault()): ChatListModel {
        val needle = query.trim()
        val filtered = if (needle.isEmpty()) {
            chats
        } else {
            chats.filter { it.titleOrFallback.contains(needle, ignoreCase = true) }
        }
        val buckets = LinkedHashMap<ChatGroup, MutableList<ChatEntry>>()
        fun add(group: ChatGroup, chat: ChatEntry) {
            buckets.getOrPut(group) { mutableListOf() }.add(chat)
        }
        val today = localDateOf(nowMs, zone)
        val yesterday = today.minusDays(1)
        for (chat in filtered) {
            when {
                chat.open -> add(ChatGroup.Active, chat)
                chat.legacy -> add(ChatGroup.OlderChats, chat)
                chat.quick -> add(ChatGroup.QuickChats, chat)
                else -> {
                    val date = localDateOf(chat.createdAt, zone)
                    add(
                        when {
                            date == today -> ChatGroup.Today
                            date == yesterday -> ChatGroup.Yesterday
                            else -> ChatGroup.Earlier
                        },
                        chat,
                    )
                }
            }
        }
        val sections = ChatGroup.entries.mapNotNull { group ->
            buckets[group]?.takeIf { it.isNotEmpty() }?.let { ChatSection(group, it) }
        }
        val emptyMessage = when {
            chats.isEmpty() -> EMPTY
            filtered.isEmpty() -> NO_MATCH
            else -> null
        }
        val showQuickChats = needle.isEmpty() && sections.none { it.group == ChatGroup.QuickChats }
        return ChatListModel(sections, emptyMessage, showQuickChats)
    }

    private fun localDateOf(at: Long, zone: ZoneId) =
        Instant.ofEpochMilli(at).atZone(zone).toLocalDate()
}

/** The header title's accessible name (`hooks/use-chat-isolation-context.ts:99-101`). */
fun chatSubtitleLabel(subtitle: String): String = "$subtitle, switch project"

/** One header title per tab (`components/mobile/MobileChatShell.tsx:235-267`), the v1 subset. */
object ShellTitles {
    const val NO_TAB = "Troupe"
    const val QUICK_CHAT = "Quick chat"
    const val NEW_CHAT = "New chat"
    const val AGENT_CHAT = "Agent Chat"
}

/**
 * The Recents row time (`lib/relative-time.ts:100-113`): today's clock, `Yesterday {clock}`,
 * `MMM d` this year, `MMM d, yyyy` older, nothing for a missing stamp.
 */
fun formatChatCreatedTime(
    createdAt: Long,
    now: Long,
    zone: ZoneId = ZoneId.systemDefault(),
    locale: Locale = Locale.getDefault(),
): String {
    if (createdAt <= 0L) return ""
    val at = Instant.ofEpochMilli(createdAt).atZone(zone)
    val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
    val date = at.toLocalDate()
    val clock = java.time.format.DateTimeFormatter.ofPattern("h:mm a", locale).format(at)
    return when {
        date == today -> clock
        date == today.minusDays(1) -> "Yesterday $clock"
        date.year == today.year -> java.time.format.DateTimeFormatter.ofPattern("MMM d", locale).format(at)
        else -> java.time.format.DateTimeFormatter.ofPattern("MMM d, yyyy", locale).format(at)
    }
}

/** The sheet in front of the shell, if any. The drawer sits under every sheet. */
sealed interface ShellSheet {
    /** The header ⋯ sheet (v1 rows only). */
    data object More : ShellSheet

    /** The project switcher (bottom sheet). */
    data object Projects : ShellSheet

    /** The host switcher (bottom sheet). */
    data object Hosts : ShellSheet

    /** A chat row's actions, opened by a long press or the row's ⋯ (over the drawer). */
    data class ChatActions(
        val chatId: String,
        val title: String,
        val renaming: Boolean = false,
        val renameDraft: String = "",
        val canRename: Boolean = true,
        val canDelete: Boolean = true,
        val isOpen: Boolean = false,
    ) : ShellSheet
}

/** A phone confirm modal (the delete confirm). */
@Immutable
data class ShellConfirm(
    val chatId: String,
    val title: String,
    val message: String,
    val confirmLabel: String = "Delete",
)

/** Everything the shell draws. [nowMs] fixes the relative times for previews and screenshots. */
@Immutable
data class ShellUiState(
    /** Header title: the active tab's name, else `Troupe`. */
    val title: String = ShellTitles.NO_TAB,
    /** `{project} · {branch}`, or `No project`. */
    val subtitle: String = "No project",
    /** Other chats in the project that need the user (the ☰ dot and the Chats badge). */
    val attentionCount: Int = 0,
    val canNewChat: Boolean = true,
    /** A chat is on screen: the More sheet offers Reload and Close. */
    val chatOnScreen: Boolean = false,
    val project: ProjectEntry? = null,
    val host: HostEntry? = null,
    val projects: List<ProjectEntry> = emptyList(),
    val hosts: List<HostEntry> = emptyList(),
    val chats: List<ChatEntry> = emptyList(),
    /** How many older chats the host has beyond the loaded page (`Load more (n more)`). */
    val moreChats: Int = 0,
    val search: String = "",
    val drawerOpen: Boolean = false,
    val sheet: ShellSheet? = null,
    val confirm: ShellConfirm? = null,
    val nowMs: Long = 0L,
    /** A TalkBack live-region announcement, e.g. the chat that just opened. */
    val announcement: String? = null,
    /** The toast over the shell, e.g. a rename the host refused. */
    val toast: ShellToast? = null,
) {
    val subtitleLabel: String get() = chatSubtitleLabel(subtitle)
    val chatList: ChatListModel get() = ChatList.build(chats, search, nowMs)
    val chatActionsTitle: String
        get() = (sheet as? ShellSheet.ChatActions)?.title ?: title
}
