package dev.usetroupe.android.feature.chat.composer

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

    /** The sheet's search narrowed to one row. */
    val attachSheetSearch = attachSheet.copy(assist = assist.copy(local = AssistLocal(sheetQuery = "comp")))

    val mentionResults = typed("Why does @login", assist.copy(files = FileSearch.Done("login", hits)))

    /** An answer for an older query is still on its way, so the menu reads as searching. */
    val mentionLoading = typed("Why does @logi", assist.copy(files = FileSearch.Done("log", hits)))

    val mentionEmpty = typed("Why does @", assist)

    val mentionNoMatches = typed("Why does @zzq", assist.copy(files = FileSearch.Done("zzq", emptyList())))

    val slashMenu = typed("/")

    val slashFiltered = typed("/co")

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

    private val launcherAssist = ComposerAssist(projectName = "troupe-web", canMention = true, skills = skills, beforeSession = true)

    /** New chat before Send: no session, so the `/` menu lists skills only. */
    val launcherSlash = PickerFakes.newChat.copy(recent = emptyList(), draft = ComposerDraft("/"), assist = launcherAssist)

    val launcherAttachSheet = PickerFakes.newChat.copy(draft = ComposerDraft(), sheet = LauncherSheet.Add, assist = launcherAssist)

    val launcherMention = PickerFakes.newChat.copy(draft = ComposerDraft("Add a test for @login"), assist = launcherAssist.copy(files = FileSearch.Done("login", hits)))
}
