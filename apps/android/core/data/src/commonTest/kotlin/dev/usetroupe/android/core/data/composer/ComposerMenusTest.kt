package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.FileNameHit
import dev.usetroupe.android.core.model.AvailableCommand
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

/** When the `@` and `/` menus open, what they list for a filter, and what a pick writes into the draft. */
class ComposerMenusTest {
    private val commands = listOf(
        AvailableCommand("review", "Review the changes so far"),
        AvailableCommand("compact", "Shorten the chat to save context"),
        AvailableCommand("init", "Write AGENTS.md for this project"),
        AvailableCommand("skill:bmad-build", "Run the bmad-build skill"),
    )
    private val skills = listOf(AgentSkill("bmad-build", "build a story end to end", "global", "/s/bmad-build/SKILL.md"))

    @Test
    fun `an at sign at a word start opens the file menu with the typed query`() {
        assertEquals(MentionTrigger(0, 1, ""), findMentionTrigger("@", 1))
        assertEquals(MentionTrigger(4, 10, "log"), findMentionTrigger("fix @login now", 8))
        assertEquals(MentionTrigger(4, 10, "login"), findMentionTrigger("fix @login now", 10))
    }

    @Test
    fun `an at sign inside a word or a caret past the word opens nothing`() {
        assertNull(findMentionTrigger("me@example.com", 6))
        assertNull(findMentionTrigger("fix @login now", 11))
        assertNull(findMentionTrigger("fix it", 3))
        assertNull(findMentionTrigger("", 0))
    }

    @Test
    fun `a slash opens the command menu wherever a word starts`() {
        assertEquals(SlashTrigger(0, 1, ""), findSlashTrigger("/", 1))
        assertEquals(SlashTrigger(0, 4, "rev"), findSlashTrigger("/review the diff", 4))
        assertEquals(SlashTrigger(4, 11, "review"), findSlashTrigger("see /review", 11))
        assertEquals(SlashTrigger(4, 7, "co"), findSlashTrigger("fix\n/co", 7))
    }

    @Test
    fun `a slash inside a word or a caret after a space or no caret opens nothing`() {
        assertNull(findSlashTrigger("/review the diff", 9))
        assertNull(findSlashTrigger("/review ", 8))
        assertNull(findSlashTrigger("open src/app", 12))
        assertNull(findSlashTrigger("see http://x", 12))
        assertNull(findSlashTrigger("/review", 0))
    }

    private fun skillNames(filter: String) = skillItems(skills, filter).map { it.value.name }

    private fun commandNames(filter: String) = commandItems(commands, skills, filter).map { it.value.name }

    @Test
    fun `no filter lists every skill and command in order and hides a command that repeats a skill`() {
        assertEquals(SlashItem.Skill("bmad-build", "build a story end to end", "/s/bmad-build/SKILL.md"), skillItems(skills, "").single().value)
        assertEquals(listOf("review", "compact", "init"), commandNames(""))
    }

    @Test
    fun `the filter matches name or description ignoring case`() {
        assertEquals(listOf("compact"), commandNames("COMP"))
        assertEquals(listOf("init"), commandNames("agents.md"))
        assertEquals(listOf("bmad-build"), skillNames("story"))
        assertEquals(emptyList(), skillNames("zzz") + commandNames("zzz"))
    }

    @Test
    fun `a skill is found without its dash or by the starts of its words or with a space`() {
        listOf("bmadbuild", "bmbu", "bmad build", "bmad-build").forEach { assertEquals(listOf("bmad-build"), skillNames(it), it) }
    }

    @Test
    fun `the closest name comes first and a description hit comes last`() {
        val many = listOf(
            AgentSkill("notes", "uses poteto-mode to write", "global", "/s/notes/SKILL.md"),
            AgentSkill("poteto-help", "guides users to the right skill", "global", "/s/poteto-help/SKILL.md"),
            AgentSkill("poteto-mode", "the agent style", "global", "/s/poteto-mode/SKILL.md"),
        )
        assertEquals(listOf("poteto-mode", "notes"), skillItems(many, "poteto-mode").map { it.value.name })
        assertEquals(listOf("poteto-mode"), skillItems(many, "potetomode").map { it.value.name })
        assertEquals(listOf("poteto-help", "poteto-mode", "notes"), skillItems(many, "poteto").map { it.value.name })
    }

    @Test
    fun `file hits become mentions joined to the root with files then folders and ignored last`() {
        val hits = listOf(
            FileNameHit("node_modules/x/login.ts", isDirectory = false, ignored = true),
            FileNameHit("src/routes/login", isDirectory = true, ignored = false),
            FileNameHit("src/login.ts", isDirectory = false, ignored = false),
        )
        assertEquals(
            listOf(
                FileMention("src/login.ts", "/w/app/src/login.ts"),
                FileMention("node_modules/x/login.ts", "/w/app/node_modules/x/login.ts"),
                FileMention("src/routes/login/", "/w/app/src/routes/login/"),
            ),
            fileMentions("/w/app/", hits),
        )
    }

    @Test
    fun `files and folders are capped apart so files never crowd folders out`() {
        val files = (1..150).map { FileNameHit("f$it.ts", isDirectory = false, ignored = false) }
        val folders = (1..30).map { FileNameHit("d$it", isDirectory = true, ignored = false) }
        val rows = fileMentions("/w", files + folders)
        assertEquals(MAX_FILE_RESULTS, rows.count { !it.isFolder })
        assertEquals(MAX_FOLDER_RESULTS, rows.count { it.isFolder })
    }

    @Test
    fun `the bold letters are the query run or else its letters in order`() {
        assertEquals(listOf(0, 1, 2, 3, 4), matchedIndices("login.css", "Login"))
        assertEquals(listOf(0, 3, 7), matchedIndices("login.css", "lis"))
        assertEquals((0..9).toList(), matchedIndices("bmad-build", "bmad build"))
        assertEquals(listOf(0, 1, 2, 3, 5, 6, 7, 8, 9), matchedIndices("bmad-build", "bmadbuild"))
        assertEquals(emptyList(), matchedIndices("login.css", "zz"))
        assertEquals(emptyList(), matchedIndices("login.css", " "))
    }
}
