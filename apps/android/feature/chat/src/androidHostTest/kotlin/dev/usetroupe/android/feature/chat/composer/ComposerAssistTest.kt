package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.ChatMention
import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.TROUPE_TOOLS
import dev.usetroupe.android.core.data.workspace.AgentSkill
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
    fun `no folder to search still opens the at menu to say so, and a view-only composer opens none`() {
        val quick = typed("see @log").let { it.copy(assist = it.assist.copy(canMention = false)) }
        assertEquals(FileSearch.NoProject, (quick.menu as InlineMenu.Mention).search)
        assertNull("Back closes it", quick.reduce(ComposerEvent.Assist(AssistEvent.DismissMenu)).menu)
        assertNull(typed("/").copy(enabled = false).menu)
    }

    private val ComposerAssist.sheetSkill: SlashItem.Skill
        get() = (sheetSections.first().rows.first() as SlashRow.Item).item as SlashItem.Skill

    private fun slash(state: ComposerUiState) = state.menu as InlineMenu.Slash

    @Test
    fun `the slash menu lists skills, commands, the chat's model and options, then the tools`() {
        val menu = slash(typed("/"))
        assertEquals(listOf("Skills", "Commands", "Model", "Effort", "Mode", "Troupe tools"), menu.sections.map { it.heading })
        assertEquals(listOf("bmad-build"), menu.sections[0].rows.map { (it as SlashRow.Item).item.name })
        assertEquals(listOf("review", "compact", "init"), menu.sections[1].rows.map { (it as SlashRow.Item).item.name })
        assertEquals(listOf("compact"), slash(typed("/comp")).rows.filterIsInstance<SlashRow.Item>().map { it.item.name })
        assertTrue(slash(typed("/zzz")).sections.isEmpty())
    }

    @Test
    fun `the section with the closest name comes first, so its row is the highlighted one`() {
        val openPlus = AgentSkill("open-the-plus-side", "", "global", "/s/open-the-plus-side/SKILL.md")
        val state = typed("/opus").let { it.copy(assist = it.assist.copy(skills = listOf(openPlus))) }
        assertEquals(listOf("Model", "Skills"), slash(state).sections.map { it.heading })
        assertEquals("Opus 4.5", (slash(state).rows.first() as SlashRow.Control).label)
    }

    @Test
    fun `the slash menu leaves the settings out while another agent takes over next`() {
        val state = typed("/")
        val armed = state.copy(picker = state.picker.copy(armedId = "codex"))
        assertEquals(listOf("Skills", "Commands", "Troupe tools"), slash(armed).sections.map { it.heading })
    }

    @Test
    fun `the slash menu finds a skill typed without its dash`() {
        assertEquals("bmad-build", (slash(typed("/bmadbuild")).rows.first() as SlashRow.Item).item.name)
    }

    @Test
    fun `a slash opens the menu wherever a word starts`() {
        assertEquals(listOf("compact"), slash(typed("fix it /compa")).rows.map { (it as SlashRow.Item).item.name })
        assertNull(typed("open src/co").menu)
    }

    @Test
    fun `the current value is marked and has no event, a risky mode is left out`() {
        val mode = slash(typed("/")).sections.single { it.heading == "Mode" }.rows.map { it as SlashRow.Control }
        // The host's mode names, as the agent sheet's Mode list shows them (chat spec v2 B3: "Plan").
        assertEquals(listOf("Ask first", "Accept edits", "Plan"), mode.map { it.label })
        assertTrue(mode.first().selected)
        assertNull(mode.first().event)
        assertEquals(ModelPickerEvent.SetOption("mode", "plan"), mode.last().event)
        val opus = slash(typed("/opus")).rows.single() as SlashRow.Control
        assertEquals(ModelPickerEvent.SelectModel("opus"), opus.event)
    }

    @Test
    fun `the filter finds an option's values by its name`() {
        assertEquals(listOf("Low", "Medium", "High", "Max"), slash(typed("/effort")).rows.map { (it as SlashRow.Control).label })
    }

    @Test
    fun `picking a model row takes the slash word out`() {
        val state = typed("fix it /opus").let { it.reduce(ComposerEvent.Assist(AssistEvent.PickControl(slash(it).trigger))) }
        assertEquals("fix it ", state.draft.text)
        assertNull(state.menu)
    }

    @Test
    fun `a menu pick replaces the slash word where it is`() {
        val start = typed("fix it /co")
        val state = start.reduce(ComposerEvent.Assist(AssistEvent.PickSlash(SlashItem.Command("compact", "Shorten"), slash(start).trigger)))
        assertEquals("fix it /compact ", state.draft.text)
        assertEquals("fix it \uE004compact\uE005 ", state.draft.displayText())
        assertNull(state.menu)
    }

    @Test
    fun `a second command is refused and the draft stays as typed`() {
        val first = typed("/re").reduce(ComposerEvent.Assist(AssistEvent.PickSlash(SlashItem.Command("review", "Review"), null)))
        val again = first.reduce(ComposerEvent.DraftChanged(first.draft.insert("then /co")))
        val state = again.reduce(ComposerEvent.Assist(AssistEvent.PickSlash(SlashItem.Command("compact", "Shorten"), slash(again).trigger)))
        assertEquals(again.draft, state.draft)
        assertEquals("This message already has a command.", state.assist.local.notice)
        assertNull(state.menu)
    }

    @Test
    fun `a skill from the sheet goes after the command that must stay first`() {
        val command = typed("the diff").reduce(ComposerEvent.Assist(AssistEvent.PickSlash(SlashItem.Command("review", "Review"), null)))
        val skill = MenuFakes.attachSheet.assist.sheetSkill
        val state = command.reduce(ComposerEvent.Assist(AssistEvent.PickSlash(skill, null)))
        assertEquals("/review bmad-build the diff", state.draft.text)
        assertEquals(listOf(0 to 7, 8 to 18), state.draft.tokens.map { it.start to it.end })
    }

    @Test
    fun `a skills failure still opens the menu with the agent's commands`() {
        val state = typed("/").let { it.copy(assist = it.assist.copy(skills = emptyList(), skillsFailure = AssistFailure.Failed)) }
        assertEquals(listOf("Commands", "Model", "Effort", "Mode", "Troupe tools"), slash(state).sections.map { it.heading })
    }

    @Test
    fun `picking a file writes the mention and the send links it`() {
        val state = typed("see @log").reduce(ComposerEvent.Assist(AssistEvent.PickFile(login)))
        assertEquals("see login.ts ", state.draft.text)
        assertEquals(listOf(DraftToken(4, 12, login.token)), state.draft.tokens)
        assertNull(state.menu)
        val blocks = sent(state.draft).blocks!!
        assertEquals(ContentBlock.Text("see (login.ts)"), blocks.wire.first())
        assertTrue(blocks.wire.last() is ContentBlock.ResourceLink)
    }

    @Test
    fun `picking a skill from the sheet puts it first, closes the sheet and frames the send`() {
        val skill = MenuFakes.attachSheet.assist.sheetSkill
        val state = MenuFakes.attachSheet.copy(draft = ComposerDraft("the login story"))
            .reduce(ComposerEvent.Assist(AssistEvent.PickSlash(skill, null)))
        assertNull(state.sheet)
        assertEquals("bmad-build the login story", state.draft.text)
        val wire = (sent(state.draft).blocks!!.wire.single() as ContentBlock.Text).text
        assertTrue(wire.startsWith("# Agent Skills\n\nbmad-build: "))
        assertTrue(wire.endsWith("---\n\n(bmad-build) the login story"))
    }

    @Test
    fun `a picked command reads as plain text on the wire and as a pill in the bubble, a typed one is only text`() {
        val state = typed("/re").reduce(ComposerEvent.Assist(AssistEvent.PickSlash(SlashItem.Command("review", "Review"), null)))
        assertEquals("/review ", state.draft.text)
        val blocks = sent(state.draft).blocks!!
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("/review")), blocks.wire)
        assertEquals(listOf<ContentBlock>(ContentBlock.Text("\uE004review\uE005")), blocks.display)
        assertNull(sent(ComposerDraft("/review ")).blocks)
    }

    private fun sent(draft: ComposerDraft) = (draft.prompt() as ComposeResult.Ready).prompt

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

    private val webhook = ChatMention("s-9", "Webhook retries", "billing-api")

    @Test
    fun `the at menu finds chats beside files, five at most`() {
        val chats = (1..7).map { ChatMention("s-$it", "Login $it", "troupe-web") } + webhook
        fun mention(text: String) = typed(text).let { it.copy(assist = it.assist.copy(chats = chats)) }.menu as InlineMenu.Mention
        assertEquals(listOf("s-1", "s-2", "s-3", "s-4", "s-5"), mention("see @").chats.map { it.id })
        assertEquals(listOf(webhook), mention("see @webh").chats)
        assertTrue(mention("see @zzz").chats.isEmpty())
    }

    @Test
    fun `a chat picked in the at menu takes the place of its word`() {
        val state = typed("go on from @web").reduce(ComposerEvent.Assist(AssistEvent.PickChat(webhook)))
        assertEquals("go on from Webhook retries ", state.draft.text)
        assertEquals("go on from \uE00AWebhook retries\u001Fs-9\uE00B ", state.draft.displayText())
        assertNull(state.menu)
    }

    @Test
    fun `a pick on a page of the sheet goes to the caret as its own word, and the sheet closes on its first view`() {
        fun picked(event: AssistEvent) = MenuFakes.attachSheet.copy(draft = ComposerDraft("look at"))
            .reduce(ComposerEvent.Assist(AssistEvent.OpenPage(AddPage.Mention)))
            .reduce(ComposerEvent.Assist(AssistEvent.SheetQuery("log")))
            .reduce(ComposerEvent.Assist(event))
        assertEquals("look at login.ts ", picked(AssistEvent.PickFile(login)).draft.text)
        assertEquals("look at Webhook retries ", picked(AssistEvent.PickChat(webhook)).draft.text)
        val state = picked(AssistEvent.PickTool(TROUPE_TOOLS.single { it.id == "canvas" }, null))
        assertEquals("look at Canvas ", state.draft.text)
        assertNull(state.sheet)
        assertNull(state.assist.local.page)
        assertEquals("", state.assist.local.sheetQuery)
    }

    @Test
    fun `a tool asks the agent in words, and takes the place of the slash word`() {
        val start = typed("draw it /canv")
        val row = slash(start).rows.first() as SlashRow.Tool
        val state = start.reduce(ComposerEvent.Assist(AssistEvent.PickTool(row.tool, slash(start).trigger)))
        assertEquals("draw it Canvas ", state.draft.text)
        assertEquals(ContentBlock.Text("draw it (Use the canvas tools from the troupe MCP server)"), sent(state.draft).blocks!!.wire.single())
    }

    @Test
    fun `the search of a page finds files and chats`() {
        val page = MenuFakes.assist.copy(chats = listOf(webhook), local = AssistLocal(page = AddPage.Mention, sheetQuery = "webhook"))
        assertEquals(FileSearch.Loading("webhook"), page.sheetFiles)
        assertEquals(listOf(webhook), page.sheetChats)
        assertEquals(emptyList<ChatMention>(), page.copy(local = page.local.copy(sheetQuery = "zzz")).sheetChats)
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
    fun `a message waits for the photo that is still coming, and takes no other`() {
        val photo = PendingAttachment.Image("p1", "shot.jpg", "image/jpeg", "aGk=")
        fun ComposerUiState.on(event: AssistEvent) = reduce(ComposerEvent.Assist(event))
        val typed = MenuFakes.attachRefused.let { it.reduce(ComposerEvent.DraftChanged(it.draft.withText("what is this"))) }
        assertEquals(SendMode.Send, typed.sendMode)

        val waits = typed.on(AssistEvent.Adding("one"))
        assertEquals(SendMode.SendDisabled, waits.sendMode)
        assertEquals(waits, waits.on(AssistEvent.Attach(photo, pick = "another")))

        val there = waits.on(AssistEvent.Attach(photo, pick = "one"))
        assertEquals(listOf(photo), there.draft.attachments)
        assertEquals(SendMode.Send, there.sendMode)

        val refused = waits.on(AssistEvent.Refused("too slow", pick = "one"))
        assertEquals("too slow", refused.assist.local.notice)
        assertEquals(SendMode.Send, refused.sendMode)

        val stopped = waits.on(AssistEvent.StopAdding("one"))
        assertEquals(SendMode.Send, stopped.sendMode)
        assertEquals("it comes late, to another message", stopped, stopped.on(AssistEvent.Attach(photo, pick = "one")))
        assertEquals(stopped, stopped.on(AssistEvent.Refused("too slow", pick = "one")))
    }

    @Test
    fun `an attachment opens and closes and leaves the draft alone`() {
        var state = MenuFakes.attachments.reduce(ComposerEvent.Assist(AssistEvent.OpenAttachment("a1")))
        assertEquals("a1", state.assist.local.openAttachment)
        state = state.reduce(ComposerEvent.Assist(AssistEvent.CloseAttachment))
        assertEquals(MenuFakes.attachments, state)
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
        val skill = MenuFakes.launcherSlash.assist.sheetSkill
        val state = MenuFakes.launcherSlash.reduce(LauncherEvent.Assist(AssistEvent.PickSlash(skill, (MenuFakes.launcherSlash.menu as InlineMenu.Slash).trigger)))
        assertEquals("bmad-build ", state.draft.text)
        assertEquals(setOf("bmad-build"), state.draft.skillPaths.keys)
    }
}
