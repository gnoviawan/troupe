package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ChatActivity
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.feature.hosts.HostRowUi
import dev.usetroupe.android.feature.hosts.HostStatusWord
import dev.usetroupe.android.feature.hosts.HostsLogic
import dev.usetroupe.android.feature.projects.shell.ChatEntry
import dev.usetroupe.android.feature.projects.shell.ChatStatus
import dev.usetroupe.android.feature.projects.shell.HostEntry
import dev.usetroupe.android.feature.projects.shell.HostKind
import dev.usetroupe.android.feature.projects.shell.ProjectColor
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.ShellTitles
import dev.usetroupe.android.hosts.FleetSnapshot
import dev.usetroupe.android.session.LinkState
import java.util.Locale
import dev.usetroupe.android.feature.projects.shell.HostStatus as ShellHostStatus

/**
 * Pure projections of the session and domain layers onto the F1 shell and F2 picker contracts.
 * No Android types and no clock reads: the ViewModels pass `nowMs` in.
 */
object ShellMapping {
    /** `ProjectColor` tokens are the desktop's names (`index.css:373-381`); unknown reads blue. */
    fun color(token: String): ProjectColor =
        ProjectColor.entries.firstOrNull { it.name.equals(token.trim(), ignoreCase = true) } ?: ProjectColor.Blue

    fun project(project: Project, activeId: String?): ProjectEntry = ProjectEntry(
        id = project.id.value,
        name = project.name,
        detail = null,
        color = color(project.color),
        isCurrent = project.id.value == activeId,
        isDefault = project.isDefault,
        archived = project.archived,
        hasPath = project.path != null,
    )

    fun projects(state: ProjectsState): List<ProjectEntry> =
        state.projects.map { project(it, state.activeProjectId?.value) }

    fun status(activity: ChatActivity): ChatStatus = when (activity) {
        ChatActivity.Idle -> ChatStatus.Idle
        ChatActivity.Running -> ChatStatus.Running
        ChatActivity.NeedsYou -> ChatStatus.NeedsYou
        ChatActivity.Unread -> ChatStatus.Unread
        ChatActivity.Failed -> ChatStatus.Failed
    }

    /**
     * The drawer list for the active project: its chats, every quick chat and every chat with no
     * project ("Older chats"). Project and quick chats take a rename; an older chat is read-only
     * and can only be deleted (`MobileRecentsList.tsx` `renamableIds`). A view-only device
     * ([canWrite] false) gets neither row, since the host refuses both.
     */
    fun chats(
        all: List<ChatSummary>,
        activeProjectId: String?,
        onScreenChatId: String?,
        canWrite: Boolean,
    ): List<ChatEntry> =
        all.filter { chat -> chat.quick || chat.legacy || chat.projectId?.value == activeProjectId }
            .map { chat ->
                val onScreen = chat.id.value == onScreenChatId
                ChatEntry(
                    id = chat.id.value,
                    title = chat.displayTitle,
                    createdAt = chat.createdAt,
                    status = status(chat.activity),
                    open = onScreen,
                    quick = chat.quick,
                    legacy = chat.legacy,
                    active = onScreen,
                    canRename = canWrite && !chat.legacy,
                    canDelete = canWrite,
                )
            }

    /**
     * Whether the shown host takes this device's writes: false only once a connection said
     * view-only (`capabilities.write`). Offline the rows stay, so a rename can fail visibly.
     */
    fun canWrite(link: LinkState?): Boolean = (link as? LinkState.Connected)?.write != false

    /** Chats of the project that need the user, other than the one on screen (the ☰ dot). */
    fun attention(all: List<ChatSummary>, activeProjectId: String?, onScreenChatId: String?): Int =
        all.count { it.needsYou && it.id.value != onScreenChatId && (it.projectId?.value == activeProjectId || it.quick) }

    fun title(onScreen: ChatSummary?): String = when {
        onScreen == null -> ShellTitles.NO_TAB
        onScreen.quick && onScreen.title.isBlank() -> ShellTitles.QUICK_CHAT
        else -> onScreen.displayTitle
    }

    fun subtitle(state: ProjectsState, onScreen: ChatSummary?): String = when {
        onScreen?.quick == true -> ShellTitles.QUICK_CHAT
        else -> state.activeProject?.name ?: "No project"
    }

    /** The picker's one status word for a host (`status.ts:55-59`). */
    fun statusWord(link: LinkState?, fleetOnline: Boolean?): HostStatusWord = when (link) {
        is LinkState.Connected -> HostStatusWord.Online
        LinkState.Connecting, is LinkState.Reconnecting -> HostStatusWord.Connecting
        is LinkState.Pending, is LinkState.NeedsPairing -> HostStatusWord.NeedsYou
        LinkState.PolicyOff -> HostStatusWord.Off
        is LinkState.Refused -> HostStatusWord.LinkLost
        LinkState.Offline, null -> if (fleetOnline == true) HostStatusWord.Online else HostStatusWord.Offline
    }

    fun shellStatus(word: HostStatusWord): ShellHostStatus = when (word) {
        HostStatusWord.Online -> ShellHostStatus.Online
        HostStatusWord.Connecting -> ShellHostStatus.Connecting
        HostStatusWord.NeedsYou, HostStatusWord.LinkLost -> ShellHostStatus.NeedsYou
        HostStatusWord.Offline, HostStatusWord.NotSetUp, HostStatusWord.Off -> ShellHostStatus.Offline
    }

    /** How the phone reaches the host, after the status word (`connect-ux/spec.md` §5.2). */
    fun routeLabel(host: SavedHost): String? = when {
        host.routes.isEmpty() -> null
        host.routes.all { it.kind == dev.usetroupe.android.core.net.connect.ConnectRouteKind.RELAY } -> "Troupe Connect"
        else -> null
    }

    fun hostRow(
        host: SavedHost,
        link: LinkState?,
        fleet: FleetSnapshot,
        activeHostId: String?,
        nowMs: Long,
    ): HostRowUi {
        val word = statusWord(link, fleet.online[host.hostId])
        return HostRowUi(
            id = host.hostId,
            name = host.name,
            status = word,
            lastSeenLabel = HostsLogic.relativeAge(host.lastSeenAt, nowMs).takeIf { it.isNotEmpty() },
            e2eeOnly = host.e2eeOnly,
            routeLabel = routeLabel(host),
            archived = host.archived,
            isActive = host.hostId == activeHostId,
            needsPairing = link is LinkState.NeedsPairing,
            statusDetail = statusDetail(link),
        )
    }

    /** Why the host is not up, after the status word: the last failed attempt, or the refusal. */
    fun statusDetail(link: LinkState?): String? = when (link) {
        is LinkState.Reconnecting -> link.detail
        is LinkState.Refused -> link.message
        else -> null
    }

    fun hostEntry(row: HostRowUi): HostEntry = HostEntry(
        id = row.id,
        name = row.name,
        kind = HostKind.Remote,
        status = shellStatus(row.status),
        e2eeOnly = row.e2eeOnly,
        isActive = row.isActive,
    )

    fun sortKey(name: String): String = name.lowercase(Locale.ROOT)
}
