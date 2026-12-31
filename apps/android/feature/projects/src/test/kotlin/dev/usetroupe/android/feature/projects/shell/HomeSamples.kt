package dev.usetroupe.android.feature.projects.shell

import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatAskKind
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.ChatFailure
import dev.usetroupe.android.core.model.ChatLastMessage
import dev.usetroupe.android.core.model.ChatStep
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.platform.localeOf
import kotlin.time.Instant
import kotlinx.datetime.TimeZone

/** The mockup's Home: eight running or fresh chats of four projects and a quick one, then older days. */
object HomeSamples {
    val now: Long = Instant.parse("2026-12-20T14:41:00Z").toEpochMilliseconds()
    private const val MINUTE = 60_000L
    private const val HOUR = 60 * MINUTE
    private const val DAY = 24 * HOUR

    val projects = listOf("troupe-web", "api-server", "billing-api", "docs-site")
        .mapIndexed { i, name -> ProjectEntry(id = name, name = name, isCurrent = i == 0) }

    fun chat(id: String, title: String, project: String?, status: RowStatus, ago: Long, unread: Boolean = false, branch: String? = null) = HomeChat(
        id = id,
        title = title,
        projectId = project,
        projectName = project,
        quick = project == null,
        status = status,
        unread = unread,
        updatedAt = now - ago,
        branch = branch,
        agentName = agent(project).first,
        agentLogo = AgentLogoSpec(agent(project).second),
    )

    private fun agent(project: String?) = when (project) {
        "api-server" -> "Codex" to "codex-acp"
        "docs-site" -> "Gemini CLI" to "gemini"
        else -> "Claude Code" to "claude-acp"
    }

    fun command(id: String, text: String?, cut: Boolean = false) = ChatAsk(
        kind = ChatAskKind.Permission,
        requestId = "r-$id",
        tool = ToolKind.Execute,
        text = text,
        cut = cut,
        options = listOf(
            PermissionOption("yes", "Allow once", PermissionOptionKind.AllowOnce),
            PermissionOption("no", "Reject", PermissionOptionKind.RejectOnce),
        ),
    )

    private val cache = chat("cache", "Clean up the build cache", "troupe-web", RowStatus.NeedsYou, 0)
    private val links = chat("links", "Check every link on the landing page", "troupe-web", RowStatus.NeedsYou, 2 * MINUTE)
    private val footer = chat("footer", "Pick the footer for signup", "troupe-web", RowStatus.NeedsYou, 4 * MINUTE)
    private val hooks = chat("hooks", "Billing webhook retries", "billing-api", RowStatus.Failed, 22 * MINUTE, unread = true)

    val resting = listOf(
        chat("dark", "Add dark mode to settings", "troupe-web", RowStatus.Idle, HOUR, unread = true),
        chat("regex", "Quick question about regex", null, RowStatus.Idle, 2 * HOUR),
        chat("notes", "Write the release notes", "docs-site", RowStatus.Idle, 5 * HOUR),
        chat("deps", "Update the dependencies", "api-server", RowStatus.Idle, 24 * HOUR),
        chat("search", "Search is slow on big folders", "troupe-web", RowStatus.Idle, 26 * HOUR),
        chat("types", "Type the event payloads", "api-server", RowStatus.Idle, 3 * DAY),
        chat("faq", "Questions people ask on the pricing page", "docs-site", RowStatus.Idle, 12 * DAY),
    )
    private val working = listOf(
        chat("flaky", "Fix the flaky login test", "api-server", RowStatus.Working, 2 * MINUTE),
        chat("rate", "Rate limit the upload route", "api-server", RowStatus.Working, 6 * MINUTE, branch = "rate-limit"),
    )
    val chats = listOf(cache, footer, hooks) + working + resting

    /** A script of 37 lines, over what the card shows. */
    val script: String = (listOf("cd ~/code/troupe-web/apps/landing && python3 - <<'PY'", "import json, re") + List(35) { "print($it)" }).joinToString("\n")

    val details = mapOf(
        "cache" to ChatDetail(ask = command("cache", "rm -rf dist .turbo && bun run build")),
        "links" to ChatDetail(ask = command("links", script)),
        "footer" to ChatDetail(ask = ChatAsk(ChatAskKind.Question, "r-footer", text = "Which footer should I keep?")),
        "hooks" to ChatDetail(failure = ChatFailure("Usage limit, resets 18:40")),
        "flaky" to ChatDetail(step = ChatStep("Running the test suite")),
        "rate" to ChatDetail(step = ChatStep("Editing `routes/upload.ts`")),
        "dark" to ChatDetail(last = ChatLastMessage("All pages follow the theme now.", files = 6)),
        "regex" to ChatDetail(last = ChatLastMessage("Use a **lookahead** for that")),
        "notes" to ChatDetail(last = ChatLastMessage("Draft is in [CHANGELOG.md](CHANGELOG.md)", files = 1)),
        "deps" to ChatDetail(last = ChatLastMessage("- 14 packages are up to date")),
    )

    /** By project, with what changed in three of them. One project has more chats than show. */
    val byProject = input(chats + links).copy(
        view = HomeView.ByProject,
        changes = mapOf("troupe-web" to DiffStat(214, 38), "api-server" to DiffStat(42, 7), "docs-site" to DiffStat(12, 3)),
    )

    /** The long script asks first. */
    val withScript = chats.filter { it.id != "cache" } + links

    fun input(chats: List<HomeChat> = this.chats, details: Map<String, ChatDetail> = this.details, answers: Map<String, HomeAnswer> = emptyMap()) =
        HomeInput(chats, projects, now, computer = "Studio", details = details, answers = answers)

    fun home(input: HomeInput = input(), before: HomeOrder = HomeOrder()): HomeUi = HomeModel.build(input, before, TimeZone.UTC, localeOf("en-GB"))
}
