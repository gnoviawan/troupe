package dev.usetroupe.android.feature.projects.shell

import java.time.LocalDateTime
import java.time.ZoneId

/**
 * Realistic shell states for previews and screenshot tests, mirroring the PWA phone evidence
 * (`/root/mobile-research/evidence/ui/02-drawer-open.png` and `03-project-host-switcher.png`):
 * project `webapp-16bf` on `main · Local`, host `vmi3545472`, four open chats in `Active`.
 * Times are fixed so the screenshots are deterministic.
 */
object ShellSamples {
    val zone: ZoneId get() = ZoneId.systemDefault()

    /** 09:00 on 19 Dec 2026, the "now" the list is captured at. */
    fun now(): Long = at(2026, 12, 19, 9, 0)

    private fun at(year: Int, month: Int, day: Int, hour: Int, minute: Int): Long =
        LocalDateTime.of(year, month, day, hour, minute).atZone(zone).toInstant().toEpochMilli()

    private fun today(hour: Int, minute: Int): Long = at(2026, 12, 19, hour, minute)

    val project = ProjectEntry(
        id = "p-webapp",
        name = "webapp-16bf",
        detail = "main · Local",
        color = ProjectColor.Blue,
        isCurrent = true,
        isDefault = true,
    )

    val host = HostEntry(
        id = "h-vmi",
        name = "vmi3545472",
        kind = HostKind.Local,
        status = HostStatus.Online,
        isActive = true,
    )

    val projects: List<ProjectEntry> = listOf(
        project,
        ProjectEntry(
            id = "p-troupe",
            name = "troupe-web",
            detail = "feat/android · Worktree",
            color = ProjectColor.Purple,
        ),
        ProjectEntry(
            id = "p-docs",
            name = "docs-site",
            detail = "main · Local",
            color = ProjectColor.Gray,
            archived = true,
        ),
    )

    val hosts: List<HostEntry> = listOf(
        host,
        HostEntry(
            id = "h-studio",
            name = "studio-mac",
            kind = HostKind.Remote,
            status = HostStatus.Online,
            e2eeOnly = true,
        ),
        HostEntry(
            id = "h-nas",
            name = "office-nas",
            kind = HostKind.Remote,
            status = HostStatus.Offline,
        ),
        HostEntry(
            id = "h-laptop",
            name = "travel-laptop",
            kind = HostKind.Remote,
            status = HostStatus.Connecting,
            tag = HostTag.ThisWindow,
        ),
    )

    /** The four chats of the drawer evidence: running, needs you, running, idle. */
    val chats: List<ChatEntry> = listOf(
        ChatEntry(
            id = "c-review",
            title = "[SUBAGENTS:60] Review the shell",
            createdAt = today(8, 11),
            status = ChatStatus.Running,
            open = true,
            active = true,
        ),
        ChatEntry(
            id = "c-ask",
            title = "[ASK:permission] Approve the write",
            createdAt = today(8, 11),
            status = ChatStatus.NeedsYou,
            open = true,
        ),
        ChatEntry(
            id = "c-dock",
            title = "[DOCK] [DURATION:120] Wait for the dock",
            createdAt = today(8, 10),
            status = ChatStatus.Running,
            open = true,
        ),
        ChatEntry(
            id = "c-shot",
            title = "[SHOT] Why does token refresh fail",
            createdAt = today(8, 9),
            status = ChatStatus.Idle,
            open = true,
        ),
    )

    /** A longer list that exercises every group, the Quick chats row and Load more. */
    val longerChats: List<ChatEntry> = chats + listOf(
        ChatEntry(
            id = "c-quick",
            title = "Quick chat",
            createdAt = today(7, 42),
            quick = true,
        ),
        ChatEntry(
            id = "c-today",
            title = "Fix the drawer focus ring",
            createdAt = today(7, 5),
            status = ChatStatus.Unread,
        ),
        ChatEntry(
            id = "c-yesterday",
            title = "Investigate the flaky socket reconnect",
            createdAt = at(2026, 12, 18, 22, 15),
        ),
        ChatEntry(
            id = "c-earlier",
            title = "Release notes for 0.9",
            createdAt = at(2026, 12, 3, 11, 30),
        ),
    )

    private val base = ShellUiState(
        title = ShellTitles.AGENT_CHAT,
        subtitle = "webapp-16bf · main",
        attentionCount = 1,
        chatOnScreen = true,
        project = project,
        host = host,
        projects = projects,
        hosts = hosts,
        chats = chats,
        nowMs = now(),
    )

    /** The header over an empty pane (`02-drawer-open.png`'s frame before the drawer). */
    fun header(): ShellUiState = base.copy(title = "Troupe", chatOnScreen = false)

    /** `02-drawer-open.png`: the drawer over the shell. */
    fun drawerOpen(): ShellUiState = base.copy(drawerOpen = true)

    /** The list with a Quick chat, recency groups and Load more. */
    fun drawerChatList(): ShellUiState = drawerOpen().copy(
        chats = longerChats,
        moreChats = 12,
    )

    fun drawerSearchNoMatch(): ShellUiState = drawerOpen().copy(search = "zzz")

    /** `03-project-host-switcher.png`: the drawer with the host picker in front. */
    fun hostSwitcher(): ShellUiState = drawerOpen().copy(sheet = ShellSheet.Hosts)

    fun projectSwitcher(): ShellUiState = drawerOpen().copy(sheet = ShellSheet.Projects)

    fun moreSheet(): ShellUiState = base.copy(sheet = ShellSheet.More)

    fun chatActions(): ShellUiState = drawerOpen().copy(
        sheet = ShellSheet.ChatActions(
            chatId = "c-review",
            title = chats.first().title,
            isOpen = true,
        ),
    )

    fun renameChat(): ShellUiState = drawerOpen().copy(
        sheet = ShellSheet.ChatActions(
            chatId = "c-quick",
            title = "Quick chat",
            renaming = true,
            renameDraft = "Quick chat",
        ),
    )

    fun deleteConfirm(): ShellUiState = drawerOpen().copy(
        confirm = ShellConfirm(
            chatId = "c-shot",
            title = "Delete chat",
            message = "Delete \u201C[SHOT] Why does token refresh fail\u201D? " +
                "This action cannot be undone.",
        ),
    )

    /** The empty list: a project whose chats have all been deleted or none started yet. */
    fun emptyDrawer(): ShellUiState = drawerOpen().copy(chats = emptyList())
}
