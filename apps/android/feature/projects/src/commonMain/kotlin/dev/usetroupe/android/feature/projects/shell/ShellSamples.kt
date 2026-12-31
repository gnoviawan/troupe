package dev.usetroupe.android.feature.projects.shell

import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.model.platform.Locale
import dev.usetroupe.android.core.model.platform.localeOf
import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toInstant

/**
 * The redesign mockup's story, as shell states for previews and screenshot tests: computers Studio
 * (online via relay) and Laptop (offline), projects troupe-web and api-server, and five chats.
 * The clock, zone and locale are fixed so every capture is the same.
 */
object ShellSamples {
    val zone: TimeZone = TimeZone.UTC
    val locale: Locale = localeOf("en-US")

    /** 09:41 on 19 Dec 2026, the mockup's clock. */
    val now: Long = at(9, 41)

    private fun at(hour: Int, minute: Int): Long =
        LocalDateTime(2026, 12, 19, hour, minute).toInstant(zone).toEpochMilliseconds()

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
    )
    val apiServer = ProjectEntry(
        id = "p-api",
        name = "api-server",
        color = ProjectColor.Green,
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

    private fun shell(chats: List<HomeChat>): ShellUiState = ShellUiState(
        attentionCount = chats.count { it.waits },
        project = troupeWeb,
        branch = "main",
        host = studio,
        projects = projects,
        hosts = hosts,
        chats = chats,
        loaded = true,
        composerTarget = ComposerTarget(projectId = troupeWeb.id, projectName = troupeWeb.name),
        nowMs = now,
        canPlace = true,
    )

    /** Needs you, Working and Today across both projects and the quick chat. */
    fun home(): ShellUiState = shell(chats)

    /** `home-scope`: what the header of [tab] opens. */
    fun scopeSheet(tab: Tab = Tab.Chats): ShellUiState = ShellReducer.reduce(home(), ShellEvent.OpenScope(tab))

    /** `home-search`: [query] in every chat but the archived ones, or in those of [filter]. */
    fun search(query: String = "claude", filter: SearchFilter? = null): SearchUi =
        SearchUi(query, filter, SearchModel.build(chats, query, filter, now, zone, locale), loaded = true)

    /** `home-hold`: a chat held on Home. */
    fun chatMenu(chatId: String = "c-dark", more: Boolean = false): ShellUiState {
        val opened = ShellReducer.reduce(home(), ShellEvent.OpenChatMenu(chatId))
        return if (more) ShellReducer.reduce(opened, ShellEvent.MoreOfChatMenu) else opened
    }

    /** v2 `J2`: the delete confirm sheet, from the menu. */
    fun deleteConfirm(): ShellUiState = ShellReducer.reduce(chatMenu(), ShellEvent.RequestDeleteChat("c-flaky"))
}
