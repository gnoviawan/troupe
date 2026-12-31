package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ChatActivity
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.platform.clockTime
import dev.usetroupe.android.core.model.platform.formatted
import dev.usetroupe.android.core.model.platform.localTime
import dev.usetroupe.android.core.model.platform.localeOf
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.feature.hosts.HostRowUi
import dev.usetroupe.android.feature.hosts.HostStatusWord
import dev.usetroupe.android.feature.hosts.HostsLogic
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.ChatHold
import dev.usetroupe.android.feature.projects.shell.ComposerTarget
import dev.usetroupe.android.feature.projects.shell.HomeChat
import dev.usetroupe.android.feature.projects.shell.HostEntry
import dev.usetroupe.android.feature.projects.shell.ProjectColor
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.RowStatus
import dev.usetroupe.android.feature.projects.shell.ShellTitles
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.hosts.FleetSnapshot
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.feature.projects.shell.HostStatus as ShellHostStatus
import kotlinx.datetime.DateTimeUnit
import kotlinx.datetime.TimeZone
import kotlinx.datetime.minus

/**
 * Pure projections of the session and domain layers onto the F1 shell and F2 picker contracts.
 * No Android types and no clock reads: the ViewModels pass `nowMs` in.
 */
object ShellMapping {
    /** `ProjectColor` tokens are the desktop's names (`index.css:373-381`); unknown reads blue. */
    fun color(token: String): ProjectColor =
        ProjectColor.entries.firstOrNull { it.name.equals(token.trim(), ignoreCase = true) } ?: ProjectColor.Blue

    fun projects(state: ProjectsState): List<ProjectEntry> = state.projects.map { project ->
        ProjectEntry(
            id = project.id.value,
            name = project.name,
            color = color(project.color),
            isCurrent = project.id == state.activeProjectId,
            isDefault = project.isDefault,
            archived = project.archived,
            hasPath = project.path != null,
        )
    }

    /**
     * A row's one status (`chat_activity`, `watch.rs` `ChatActivityRecord`): needs you beats busy,
     * and a chat the host closed with an error, or whose last turn is one of [failures], is failed.
     * Unread is a separate dot.
     */
    fun status(chat: ChatSummary, failures: Map<SessionId, ChatTurnEnd?> = emptyMap()): RowStatus = when (chat.activity) {
        ChatActivity.NeedsYou -> RowStatus.NeedsYou
        ChatActivity.Running -> RowStatus.Working
        ChatActivity.Failed -> RowStatus.Failed
        ChatActivity.Idle, ChatActivity.Unread -> {
            val turnFailed = chat.id in failures && failures[chat.id] == chat.turnEnd
            if (turnFailed || chat.status == PersistedSessionStatus.Error) RowStatus.Failed else RowStatus.Idle
        }
    }

    /**
     * Every chat on the host, for Home and search. Fields: title, project, quick and legacy from
     * the `chat_history` index (`PersistedSessionSummary`); status and unread from `chat_activity`;
     * the last activity time from `lastActivityAt`; the agent from `stableAgentNamespace`
     * (`config:<configId>`) matched to the agent catalog. Project and quick chats take a rename; a
     * legacy chat only a delete (`MobileRecentsList.tsx` `renamableIds`). A view-only device
     * ([canWrite] false) gets neither.
     */
    fun homeChats(
        all: List<ChatSummary>,
        projects: ProjectsState,
        entries: List<ComposerAgentEntry>,
        onScreenChatId: String?,
        canWrite: Boolean,
        failures: Map<SessionId, ChatTurnEnd?> = emptyMap(),
        holds: Map<SessionId, ChatHold> = emptyMap(),
    ): List<HomeChat> {
        val names = projects.projects.associate { it.id to it.name }
        val agents = entries.associateBy { it.configId }
        return all.map { chat ->
            val agent = chat.agentConfigId?.let(agents::get)
            HomeChat(
                id = chat.id.value,
                title = chat.displayTitle,
                projectId = chat.projectId?.value,
                projectName = chat.projectId?.let(names::get),
                quick = chat.quick,
                legacy = chat.legacy,
                status = status(chat, failures),
                unread = chat.unread,
                updatedAt = chat.updatedAt.takeIf { it > 0L } ?: chat.createdAt,
                agentName = agent?.name,
                agentLogo = agent?.let(ChatMapping::logo),
                pinned = chat.pinned,
                open = chat.isOrWas(onScreenChatId),
                branch = chat.worktreeBranch,
                model = chat.modelName ?: chat.modelId,
                archived = chat.archived,
                canRename = canWrite && !chat.legacy,
                canDelete = canWrite,
                hold = holds[chat.id] ?: chat.chainIds.firstNotNullOfOrNull(holds::get),
            )
        }
    }

    /** The chat [id], also by the id it had before it switched agents. */
    fun chatOf(id: String?, all: List<ChatSummary>): ChatSummary? =
        all.firstOrNull { it.id.value == id } ?: all.firstOrNull { it.isOrWas(id) }

    private fun ChatSummary.isOrWas(id: String?): Boolean = this.id.value == id || chainIds.any { it.value == id }

    /** What each chat is in the middle of that its next agent has to survive. */
    fun holds(moving: Set<SessionId>, restarting: Set<SessionId>): Map<SessionId, ChatHold> =
        restarting.associateWith { ChatHold.Restarting } + moving.associateWith { ChatHold.Moving }

    /** The project whose Terminal and Files [chat] can go on in: an archived one is not shown anywhere. */
    fun projectOf(chat: ChatSummary?, all: ProjectsState): Project? =
        chat?.projectId?.let { id -> all.projects.firstOrNull { it.id == id && !it.archived } }

    /**
     * Whether the shown host takes this device's writes: false once a connection said view-only
     * (`capabilities.write`), also while that connection comes back. Offline the rows stay, so a
     * rename can fail visibly.
     */
    fun canWrite(link: LinkState?): Boolean = link?.mayWrite != false

    /** Chats that wait for the user, other than the one on screen: the amber count on Chats. */
    fun attention(chats: List<HomeChat>): Int = chats.count { it.waits && !it.archived && !it.open }

    /** The waiting chat after the one on screen, in Home's order: who asks, then what failed, the pinned first, then the newest. */
    fun nextWaiting(chats: List<HomeChat>): String? {
        val order = compareBy<HomeChat> { it.status != RowStatus.NeedsYou }.thenByDescending { it.pinned }.thenByDescending { it.updatedAt }
        val waiting = chats.filter { it.waits && !it.archived }.sortedWith(order)
        val here = waiting.indexOfFirst { it.open }
        return (waiting.drop(here + 1) + waiting).firstOrNull { !it.open }?.id
    }

    fun title(onScreen: ChatSummary?): String = when {
        onScreen == null -> ShellTitles.NO_TAB
        onScreen.quick && onScreen.title.isBlank() -> ShellTitles.QUICK_CHAT
        else -> onScreen.displayTitle
    }

    /**
     * Where the chat runs, the start of the top bar's second line (`describeProjectSubtitle`): its
     * project, "Quick chat", or "No project". The chat's branch follows it ([ChatViewModel.branch]).
     */
    fun place(state: ProjectsState, onScreen: ChatSummary?): String = when {
        onScreen == null -> state.activeProject?.name ?: HomeChat.NO_PROJECT
        onScreen.quick -> ShellTitles.QUICK_CHAT
        else -> state.projects.firstOrNull { it.id == onScreen.projectId }?.name ?: HomeChat.NO_PROJECT
    }

    /** The chat's agent as the catalog lists it. */
    fun agent(onScreen: ChatSummary?, entries: List<ComposerAgentEntry>): ComposerAgentEntry? =
        onScreen?.agentConfigId?.let { id -> entries.firstOrNull { it.configId == id } }

    /** Where Home's composer starts a chat: the picked project, a quick chat, or on all chats the active project. */
    fun composerTarget(filter: ChatFilter, state: ProjectsState): ComposerTarget {
        val startable = state.projects.filter { it.canStartChats }
        val project = when (filter) {
            ChatFilter.Quick -> null
            is ChatFilter.Project -> startable.firstOrNull { it.id.value == filter.id }
            ChatFilter.All -> state.activeProject?.takeIf { it.canStartChats }
        }
        return ComposerTarget(project?.id?.value, project?.name)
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
        host.routes.all { it.kind == ConnectRouteKind.RELAY } -> "Troupe Connect"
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
            routeDetail = routeDetail(host, online = word == HostStatusWord.Online),
            lastSeenDetail = lastSeenLong(host.lastSeenAt, nowMs),
            pairedLabel = host.addedAt.takeIf { it > 0 }?.let { shortDate(it, nowMs) },
        )
    }

    /**
     * A computer page's Route line: the kind of the route that last signed in on any network
     * (`SavedHost.lastRouteByNetwork`), else the first stored route; `(last time)` while offline.
     */
    fun routeDetail(host: SavedHost, online: Boolean): String? {
        val lastUrl = host.lastRouteByNetwork.values.firstOrNull()
        val route = host.routes.firstOrNull { it.url == lastUrl } ?: host.routes.firstOrNull() ?: return null
        val label = when (route.kind) {
            ConnectRouteKind.LAN -> "Same Wi-Fi"
            ConnectRouteKind.RELAY, ConnectRouteKind.CONNECT_RELAY -> "Relay"
            ConnectRouteKind.TAILNET -> "Tailnet"
            ConnectRouteKind.TUNNEL, ConnectRouteKind.CLOUDFLARED -> "Tunnel"
            else -> route.url.substringAfter("://").substringBefore('/').ifEmpty { route.url }
        }
        return if (online) label else "$label (last time)"
    }

    /** When a computer was last there, after "last seen": `today, 09:12`, `yesterday, 18:40`, `3 Dec`. */
    fun lastSeenLong(atMs: Long, nowMs: Long, zone: TimeZone = TimeZone.currentSystemDefault()): String? {
        if (atMs <= 0L) return null
        val at = localTime(atMs, zone)
        val today = localTime(nowMs, zone).date
        val day = when (at.date) {
            today -> "today"
            today.minus(1, DateTimeUnit.DAY) -> "yesterday"
            else -> return shortDate(atMs, nowMs, zone)
        }
        return "$day, ${at.clockTime(PhoneClock.hours24.value, US)}"
    }

    /** When a device was last there, at the end of its row: `now`, `5m`, `2h`, then `3 Dec`. */
    fun lastSeenShort(atMs: Long, nowMs: Long, zone: TimeZone = TimeZone.currentSystemDefault()): String =
        if (atMs > 0 && nowMs - atMs >= DAY_MS) shortDate(atMs, nowMs, zone) else HostsLogic.relativeAge(atMs, nowMs)

    private const val DAY_MS = 86_400_000L
    private val US = localeOf("en-US")

    /** `3 Dec`, with the year when it is not this year. */
    fun shortDate(atMs: Long, nowMs: Long, zone: TimeZone = TimeZone.currentSystemDefault()): String {
        val date = localTime(atMs, zone).date
        val sameYear = date.year == localTime(nowMs, zone).year
        return date.formatted(if (sameYear) "d MMM" else "d MMM yyyy", US)
    }

    /** Why the host is not up, after the status word: the last failed attempt, or the refusal. */
    fun statusDetail(link: LinkState?): String? = when (link) {
        is LinkState.Reconnecting -> link.detail
        is LinkState.Refused -> link.message
        else -> null
    }

    /** A Settings Computers row: the name, one status word and the in-use mark. */
    fun settingsComputer(row: HostRowUi): SettingsComputer = SettingsComputer(
        id = row.id,
        name = row.name,
        status = when (row.status) {
            HostStatusWord.Online -> ComputerStatus.Online
            HostStatusWord.Connecting -> ComputerStatus.Connecting
            HostStatusWord.NeedsYou, HostStatusWord.LinkLost -> ComputerStatus.NeedsYou
            HostStatusWord.Offline, HostStatusWord.NotSetUp, HostStatusWord.Off -> ComputerStatus.Offline
        },
        inUse = row.isActive,
    )

    /** The sheet row's words after the status: how the phone reaches it, or when it was last seen. */
    fun hostEntry(row: HostRowUi): HostEntry = HostEntry(
        id = row.id,
        name = row.name,
        status = shellStatus(row.status),
        detail = when (row.status) {
            HostStatusWord.Online -> row.routeLabel?.let { "via $it" }
            HostStatusWord.Offline -> row.lastSeenLabel?.let { "last seen $it" }
            else -> row.statusDetail
        },
        e2eeOnly = row.e2eeOnly,
        isActive = row.isActive,
    )

    fun sortKey(name: String): String = name.lowercase()
}
