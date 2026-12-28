package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.ChatMention
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.model.AvailableCommand

/** The attach sheet and the `@` and `/` menus in each state, for screenshots (mockup `c-attach`). */
object MenuFakes {
    private val commands = listOf(
        AvailableCommand("review", "Review the changes so far"),
        AvailableCommand("compact", "Shorten the chat to save context"),
        AvailableCommand("init", "Write AGENTS.md for this project"),
    )
    private val skills = listOf(AgentSkill("bmad-build", "build a story end to end", "project", "/src/troupe-web/.agents/skills/bmad-build/SKILL.md"))

    private val root = "/src/troupe-web"
    private val hits = listOf("src/auth/login.ts", "src/auth/login-form.tsx", "tests/e2e/login.spec.ts", "docs/login-flow.md")
        .map { FileMention(it, "$root/$it") }

    val assist = ComposerAssist(projectName = "troupe-web", canMention = true, commands = commands, skills = skills)

    private val chat = ComposerUiState(picker = PickerFakes.chat, agentName = "Claude Code", assist = assist)

    private fun typed(text: String, assist: ComposerAssist = this.assist) = chat.copy(draft = ComposerDraft(text), assist = assist)

    /** `c-attach`: the sheet over an idle chat. */
    val attachSheet = chat.copy(sheet = ComposerSheet.Add)

    private val otherChats = listOf(
        ChatMention("s-rate", "Rate limit the upload route", "api-server"),
        ChatMention("s-dark", "Add dark mode to settings", "troupe-web"),
        ChatMention("s-regex", "Quick question about regex", "Quick chat"),
        ChatMention("s-login", "Fix the flaky login test", "troupe-web"),
    )

    /** `p-add`: what Studio has for a chat in troupe-web. */
    val add = assist.copy(
        computerName = "Studio",
        chats = otherChats,
        changed = listOf("src/pages/settings.tsx", "src/styles/theme.css", "src/ui/toggle.tsx").map { FileMention(it, "$root/$it") },
        skills = listOf(
            "review" to "Check a change before it lands",
            "fix-ci" to "Find why a check failed and fix it",
            "release-notes" to "Write notes from merged work",
            "polish-ui" to "Spacing, type and motion pass",
            "test-plan" to "List the cases worth testing",
        ).map { (name, description) -> AgentSkill(name, description, "project", "$root/.agents/skills/$name/SKILL.md") },
        commands = listOf(AvailableCommand("compact", "Make room in a long chat"), AvailableCommand("clear", "Start again with the same files")),
    )

    fun page(page: AddPage, query: String = "", of: ComposerAssist = add) = of.copy(local = AssistLocal(page = page, sheetQuery = query))

    /** `p-mention` after a word: the files of the project, then the chats with it in their name. */
    val addMentionFound = page(AddPage.Mention, "login").copy(files = FileSearch.Done("login", hits))

    /** The `@` menu lists chats after the files. */
    val mentionChats = typed("Why does @login", add.copy(files = FileSearch.Done("login", hits)))

    /** Files, chats, skills with names that need more than the row has. */
    val addLong = add.copy(
        computerName = "thio-macbook-pro-16-in-the-back-office",
        chats = listOf(ChatMention("s-long", "Move the billing webhook retries to the queue and keep the order of the events per customer", "internal-tools-and-dashboards-monorepo")),
        changed = listOf("packages/very-long-package-name/src/components/settings/notification-preferences-form.stories.tsx").map { FileMention(it, "$root/$it") },
    )

    val mentionResults = typed("Why does @login", assist.copy(files = FileSearch.Done("login", hits)))

    /** An answer for an older query is still on its way, so the menu reads as searching. */
    val mentionLoading = typed("Why does @logi", assist.copy(files = FileSearch.Done("log", hits)))

    val mentionEmpty = typed("Why does @", assist)

    val mentionNoMatches = typed("Why does @zzq", assist.copy(files = FileSearch.Done("zzq", emptyList())))

    val slashMenu = typed("/")

    val slashFiltered = typed("/co")

    /** A skill typed without its dash, over skills that do not match. */
    val slashFuzzy = typed(
        "/bmadbuild",
        assist.copy(skills = listOf(AgentSkill("notes", "keep notes", "global", "/s/notes/SKILL.md")) + skills),
    )

    val slashEmpty = typed("/zzz")

    /** A small gradient PNG, so the photo chip draws a real thumbnail. */
    private const val PNG = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAZ0lEQVR42pXCIQqAMAAF0H8wo9FoNBrFIGIQMQxZEFkYsjBkYcjCEIOIweDZPMN/PCT1R0XavFRk3UNF3l9UFONJRSkiFZUMVLSzp2JQjopJWyoWY6hYraZic4qK3c9UHEFScUdB/QGUzqQQQ2mFbQAAAABJRU5ErkJggg=="

    val attachments = chat.copy(
        draft = ComposerDraft(
            "What is wrong on this screen?",
            attachments = listOf(
                PendingAttachment.Image("a1", "login-error.jpg", "image/png", PNG),
                PendingAttachment.TextFile("a2", "console-log.txt", "text/plain", "TypeError: token is undefined"),
            ),
        ),
    )

    /** The last pick was refused: the reason shows over the editor. */
    val attachRefused = chat.copy(assist = assist.copy(local = AssistLocal(notice = "design.sketch can't be attached. Pick a photo or a text file.")))

    private val launcherAssist = ComposerAssist(projectName = "troupe-web", canMention = true, canPickProject = true, skills = skills, beforeSession = true)

    /** New chat before Send: no session, so the `/` menu lists skills only. */
    val launcherSlash = PickerFakes.newChat.copy(recent = emptyList(), draft = ComposerDraft("/"), assist = launcherAssist)

    val launcherMention = PickerFakes.newChat.copy(draft = ComposerDraft("Add a test for @login"), assist = launcherAssist.copy(files = FileSearch.Done("login", hits)))

    /** Chat v2 flow A: New chat in troupe-web on thio-desktop, Claude Code before Send. */
    private val startAssist = launcherAssist.copy(skills = skills + AgentSkill("frontend-design", "Design and build UI from a brief", "global", "/home/me/.agents/skills/frontend-design/SKILL.md"))

    private val start = PickerFakes.newChat.copy(
        recent = emptyList(),
        draft = ComposerDraft(),
        computerName = "thio-desktop",
        branch = "main",
        assist = startAssist,
    )

    /** A1: the empty start with the computer and branch strip. */
    val a1NewChat = start

    private val loginHits = listOf(
        FileMention("src/styles/login.css", "$root/src/styles/login.css"),
        FileMention("tests/e2e/login.spec.ts", "$root/tests/e2e/login.spec.ts"),
        FileMention("src/routes/login/", "$root/src/routes/login/"),
    )

    /** A2: `@login` lists files, then the folder; matched letters bold, the top row filled. */
    val a2Mention = start.copy(draft = ComposerDraft("The button overlaps the footer in @login"), assist = startAssist.copy(files = FileSearch.Done("login", loginHits)))

    /** A3: `/` in a running chat: skills, commands, then the chat's Model, Effort and Mode. */
    val a3Slash = chat.copy(draft = ComposerDraft("/"), assist = assist.copy(skills = startAssist.skills))

    /** A3 before Send: no session, so skills only, filtered by `/fr`. */
    val a3SlashNewChat = start.copy(draft = ComposerDraft("/fr"))

    /** `GET /skills` failed: the menu says so under the agent's commands, with Retry. */
    val slashSkillsFailed = typed("/", assist.copy(skills = emptyList(), skillsFailure = AssistFailure.Failed))

    /** An older host refuses the skills route: one muted line, and the commands stay usable. */
    val slashHostTooOld = slashSkillsFailed.copy(assist = slashSkillsFailed.assist.copy(skillsFailure = AssistFailure.HostTooOld))

    val mentionFailed = typed("Why does @login", assist.copy(files = FileSearch.Failed("login", AssistFailure.Failed)))

    /** A quick chat has no folder: `@` says so instead of staying silent. */
    val mentionNoProject = start.copy(projectName = null, projectId = null, branch = null, draft = ComposerDraft("Look at @"), assist = startAssist.copy(projectName = null, canMention = false))

    /** A5: two photos and a file inside the composer card, Send lit. */
    val a5Ready = start.copy(
        draft = ComposerDraft(
            "The login button overlaps the footer on small phones.",
            attachments = listOf(
                PendingAttachment.Image("r1", "screen-1.png", "image/png", PNG),
                PendingAttachment.Image("r2", "screen-2.png", "image/png", PNG),
                PendingAttachment.TextFile("r3", "report.log", "text/plain", "x".repeat(212 * 1024)),
            ),
        ),
    )
}
