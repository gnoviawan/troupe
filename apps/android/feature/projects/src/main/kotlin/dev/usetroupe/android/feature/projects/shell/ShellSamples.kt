package dev.usetroupe.android.feature.projects.shell

import dev.usetroupe.android.core.design.AgentLogoSpec
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.Locale

/**
 * The redesign mockup's story, as shell states for previews and screenshot tests: computers Studio
 * (online via relay) and Laptop (offline), projects troupe-web and api-server, and five chats.
 * The clock, zone and locale are fixed so every capture is the same.
 */
object ShellSamples {
    val zone: ZoneId = ZoneOffset.UTC
    val locale: Locale = Locale.US

    /** 09:41 on 19 Dec 2026, the mockup's clock. */
    val now: Long = at(9, 41)

    private fun at(hour: Int, minute: Int): Long =
        LocalDateTime.of(2026, 12, 19, hour, minute).atZone(zone).toInstant().toEpochMilli()

    private val claude = AgentLogoSpec(templateId = "claude-acp")
    private val codex = AgentLogoSpec(templateId = "codex-acp")
    private val gemini = AgentLogoSpec(templateId = "gemini")

    val studio = HostEntry(id = "h-studio", name = "Studio", status = HostStatus.Online, detail = "via relay", isActive = true)
    val laptop = HostEntry(id = "h-laptop", name = "Laptop", status = HostStatus.Offline, detail = "last seen 2m")

    val troupeWeb = ProjectEntry(
        id = "p-web",
        name = "troupe-web",
        color = ProjectColor.Blue,
        isCurrent = true,
        isDefault = true,
        chatCount = 3,
        workingCount = 1,
        needsYouCount = 1,
    )
    val apiServer = ProjectEntry(
        id = "p-api",
        name = "api-server",
        color = ProjectColor.Green,
        chatCount = 1,
        workingCount = 1,
    )

    val projects: List<ProjectEntry> = listOf(troupeWeb, apiServer)
    val hosts: List<HostEntry> = listOf(studio, laptop)

    val chats: List<HomeChat> = listOf(
        HomeChat(
            id = "c-dark",
            title = "Add dark mode to settings",
            projectId = troupeWeb.id,
            projectName = troupeWeb.name,
            status = RowStatus.NeedsYou,
            updatedAt = now,
            agentName = "Claude Code",
            agentLogo = claude,
        ),
        HomeChat(
            id = "c-flaky",
            title = "Fix the flaky login test",
            projectId = troupeWeb.id,
            projectName = troupeWeb.name,
            status = RowStatus.Working,
            updatedAt = at(9, 39),
            agentName = "Claude Code",
            agentLogo = claude,
            open = true,
        ),
        HomeChat(
            id = "c-rate",
            title = "Rate limit the upload route",
            projectId = apiServer.id,
            projectName = apiServer.name,
            status = RowStatus.Working,
            updatedAt = at(9, 38),
            agentName = "Codex",
            agentLogo = codex,
        ),
        HomeChat(
            id = "c-regex",
            title = "Quick question about regex",
            quick = true,
            unread = true,
            updatedAt = at(7, 23),
            agentName = "Claude Code",
            agentLogo = claude,
        ),
        HomeChat(
            id = "c-notes",
            title = "Write the release notes",
            projectId = troupeWeb.id,
            projectName = troupeWeb.name,
            updatedAt = at(6, 2),
            agentName = "Gemini CLI",
            agentLogo = gemini,
        ),
    )

    private fun shell(chats: List<HomeChat>, filter: ChatFilter = ChatFilter.All): ShellUiState {
        val target = ComposerTarget(projectId = troupeWeb.id, projectName = troupeWeb.name)
        return ShellUiState(
            attentionCount = chats.count { it.status == RowStatus.NeedsYou },
            project = troupeWeb,
            host = studio,
            projects = projects,
            hosts = hosts,
            chats = chats,
            loaded = true,
            filter = filter,
            home = HomeModel.build(chats, projects, filter, loaded = true, nowMs = now, zone = zone, locale = locale),
            composerTarget = target,
            nowMs = now,
        )
    }

    /** `home.png`: Needs you, Working and Today across both projects and the quick chat. */
    fun home(): ShellUiState = shell(chats)

    /** api-server picked with no chat left in it: the empty filter line. */
    fun emptyFilter(): ShellUiState = shell(chats.filter { it.projectId != apiServer.id }, ChatFilter.Project(apiServer.id))

    /** `b-first-day.png`: no chat on Studio yet. */
    fun firstDay(): ShellUiState = shell(emptyList())

    /** `b-projects.png`: the projects sheet over Home. */
    fun projectsSheet(): ShellUiState = ShellReducer.reduce(home(), ShellEvent.OpenProjects)

    /** `b-switch-computer.png`: the computers sheet over Home. */
    fun computersSheet(): ShellUiState = ShellReducer.reduce(home(), ShellEvent.OpenComputers)

    /** `b-search.png`, titles only: [query] across every project and quick chat. */
    fun search(query: String = "login"): ShellUiState = home().copy(
        search = query,
        searchResults = SearchModel.build(chats, projects, query, studio.name, now, zone, locale),
    )

    /** `b-chat-actions.png`: the long-press actions of the working chat. */
    fun chatActions(): ShellUiState = ShellReducer.reduce(home(), ShellEvent.OpenChatActions("c-flaky"))

    /** v2 `J1`: the chat on screen's header menu. */
    fun chatMenu(): ShellUiState {
        val onScreen = home().let { it.copy(chatOnScreen = "c-flaky", title = it.chats.first { c -> c.id == "c-flaky" }.titleOrFallback) }
        return ShellReducer.reduce(onScreen, ShellEvent.OpenChatMenu)
    }

    /** v2 `J2`: the delete confirm sheet, from the menu. */
    fun deleteConfirm(): ShellUiState = ShellReducer.reduce(chatMenu(), ShellEvent.RequestDeleteChat("c-flaky"))

    /** Terminal, Files or GitHub before its unit lands: the same shell state as Home. */
    fun stubTab(): ShellUiState = home()

    /** Home's one-line composer aimed at the state's target, with Claude Code picked. */
    fun composer(state: ShellUiState): QuickComposerUi = QuickComposerUi(
        placeholder = state.composerTarget.placeholder,
        agentName = "Claude Code",
        agentLogo = claude,
    )
}
