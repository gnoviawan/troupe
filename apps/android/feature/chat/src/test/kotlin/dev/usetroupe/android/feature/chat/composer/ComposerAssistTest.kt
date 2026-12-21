package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.model.ContentBlock
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The menus a draft opens and what a pick from the sheet or a menu does to the draft and the send. */
class ComposerAssistTest {
    private val login = FileMention("src/auth/login.ts", "/src/troupe-web/src/auth/login.ts")

    private fun typed(text: String, files: FileSearch = FileSearch.Idle) =
        MenuFakes.slashMenu.copy(draft = ComposerDraft(text), assist = MenuFakes.assist.copy(files = files))

    @Test
    fun `the at menu searches the typed word and shows an older answer as loading`() {
        val done = typed("see @login", FileSearch.Done("login", listOf(login)))
        assertEquals(FileSearch.Done("login", listOf(login)), (done.menu as InlineMenu.Mention).search)
        assertEquals(FileSearch.Loading("logi"), (typed("see @logi", FileSearch.Done("log", listOf(login))).menu as InlineMenu.Mention).search)
        assertEquals(FileSearch.Idle, (typed("see @").menu as InlineMenu.Mention).search)
    }

    @Test
    fun `no folder to search means no at menu, and a view-only composer opens none`() {
        val quick = typed("see @log").let { it.copy(assist = it.assist.copy(canMention = false)) }
        assertNull(quick.menu)
        assertNull(typed("/").copy(enabled = false).menu)
    }

    @Test
    fun `the slash menu lists commands then skills for the filter`() {
        assertEquals(listOf("review", "compact", "init", "bmad-build"), (typed("/").menu as InlineMenu.Slash).items.map { it.name })
        assertEquals(listOf("compact"), (typed("/co").menu as InlineMenu.Slash).items.map { it.name })
        assertTrue((typed("/zzz").menu as InlineMenu.Slash).items.isEmpty())
        assertNull(typed("fix /co").menu)
    }

    @Test
    fun `picking a file writes the mention and the send links it`() {
        val state = typed("see @log").reduce(ComposerEvent.Assist(AssistEvent.PickFile(login)))
        assertEquals("see @src/auth/login.ts ", state.draft.text)
        assertEquals(listOf(login), state.draft.mentions)
        assertNull(state.menu)
        val blocks = state.draft.prompt()!!.blocks!!
        assertEquals(ContentBlock.Text("see (src/auth/login.ts)"), blocks.wire.first())
        assertTrue(blocks.wire.last() is ContentBlock.ResourceLink)
    }

    @Test
    fun `picking a skill from the sheet puts it first, closes the sheet and frames the send`() {
        val skill = MenuFakes.attachSheet.assist.sheetItems.last() as SlashItem.Skill
        val state = MenuFakes.attachSheet.copy(draft = ComposerDraft("the login story"))
            .reduce(ComposerEvent.Assist(AssistEvent.PickSlash(skill)))
        assertNull(state.sheet)
        assertEquals("/bmad-build the login story", state.draft.text)
        val wire = (state.draft.prompt()!!.blocks!!.wire.single() as ContentBlock.Text).text
        assertTrue(wire.startsWith("# Agent Skills\n\nbmad-build: "))
        assertTrue(wire.endsWith("---\n\n(bmad-build) the login story"))
    }

    @Test
    fun `a command stays plain text on the wire`() {
        val state = typed("/re").reduce(ComposerEvent.Assist(AssistEvent.PickSlash(SlashItem.Command("review", "Review"))))
        assertEquals("/review ", state.draft.text)
        assertNull(state.draft.prompt()!!.blocks)
    }

    @Test
    fun `Back closes a menu until its word goes away`() {
        var state = typed("see @log").reduce(ComposerEvent.Assist(AssistEvent.DismissMenu))
        assertNull(state.menu)
        state = state.reduce(ComposerEvent.DraftChanged(state.draft.withText("see @logi")))
        assertNull(state.menu)
        state = state.reduce(ComposerEvent.DraftChanged(state.draft.withText("see ")))
        state = state.reduce(ComposerEvent.DraftChanged(state.draft.withText("see @")))
        assertTrue(state.menu is InlineMenu.Mention)
    }

    @Test
    fun `Mention a file adds an at sign as its own word and closes the sheet`() {
        val state = MenuFakes.attachSheet.copy(draft = ComposerDraft("look at")).reduce(ComposerEvent.Assist(AssistEvent.StartMention))
        assertEquals("look at @", state.draft.text)
        assertNull(state.sheet)
        assertTrue(state.menu is InlineMenu.Mention)
    }

    @Test
    fun `an attachment alone can be sent, and typing keeps it`() {
        val photo = PendingAttachment.Image("p1", "shot.jpg", "image/jpeg", "aGk=")
        var state = MenuFakes.attachRefused.reduce(ComposerEvent.Assist(AssistEvent.Attach(photo)))
        assertNull(state.assist.local.notice)
        assertEquals(SendMode.Send, state.sendMode)
        state = state.reduce(ComposerEvent.DraftChanged(state.draft.withText("what is this")))
        assertEquals(listOf(photo), state.draft.attachments)
        state = state.reduce(ComposerEvent.Assist(AssistEvent.RemoveAttachment("p1")))
        assertTrue(state.draft.attachments.isEmpty())
    }

    @Test
    fun `a refused pick shows its reason until the next edit`() {
        var state = MenuFakes.slashMenu.reduce(ComposerEvent.Assist(AssistEvent.Refused("too big")))
        assertEquals("too big", state.assist.local.notice)
        state = state.reduce(ComposerEvent.DraftChanged(state.draft.withText("/r")))
        assertNull(state.assist.local.notice)
    }

    @Test
    fun `the launcher menus run on the same reducer`() {
        val skill = MenuFakes.launcherSlash.assist.sheetItems.single()
        val state = MenuFakes.launcherSlash.reduce(LauncherEvent.Assist(AssistEvent.PickSlash(skill)))
        assertEquals("/bmad-build ", state.draft.text)
        assertEquals(listOf("bmad-build"), state.draft.skills.map { it.name })
    }
}
