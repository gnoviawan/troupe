package dev.usetroupe.android.drafts

import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import java.io.File
import kotlinx.coroutines.test.runTest
import okio.Path.Companion.toOkioPath
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class FileDraftStoreTest {
    @get:Rule
    val temp = TemporaryFolder()

    private var now = 1_766_000_000_000L
    private val dir get() = File(temp.root, "drafts")
    private val chat = DraftKey.Chat("host-a", "c1")

    /** Another instance on the same files: the app after its process died. */
    private fun store() = FileDraftStore(dir.toOkioPath(), clock = { now })

    private val picture = PendingAttachment.Image("a1", "login-error.png", "image/png", "aGVsbG8=")
    private val log = PendingAttachment.TextFile("a2", "console.txt", "text/plain", "TypeError: token is undefined")
    private val kept = PendingAttachment.Kept("a3", "notes", "text/plain", ContentBlock.Text("as it was sent"))

    private val full = ComposerDraft("Run ")
        .pickAtEnd(PromptToken.Skill("review"))
        .insert("on ")
        .pickAtEnd(PromptToken.File("login.ts", "/w/src/login.ts"))
        .insert("please")
        .copy(selectionStart = 2, selectionEnd = 3, attachments = listOf(picture, log, kept), skillPaths = mapOf("review" to "/skills/review/SKILL.md"))

    @Test
    fun aDraftComesBackAsItWas() = runTest {
        store().write(chat, full)
        val back = store().read(chat)
        assertEquals(
            "Run " + PromptToken.Skill("review").raw + " on " + PromptToken.File("login.ts", "/w/src/login.ts").raw + " please",
            back?.displayText(),
        )
        assertEquals(full, back)
        assertNull("another chat has its own", store().read(DraftKey.Chat("host-a", "c2")))
        assertEquals(setOf<DraftKey>(chat), store().hosts().keys)
    }

    @Test
    fun aFileThatIsGoneLeavesTheRestOfTheDraft() = runTest {
        store().write(chat, full)
        dir.walk().single { it.isFile && it.readText() == picture.data }.delete()
        val back = store().read(chat)
        assertEquals(full.text, back?.text)
        assertEquals(listOf(log, kept), back?.attachments)
    }

    @Test
    fun aRemovedFileLeavesTheDiskWithTheNextSave() = runTest {
        store().write(chat, full)
        store().write(chat, full.copy(attachments = listOf(log)))
        assertEquals("the draft and its one file", 2, dir.walk().count { it.isFile })
        assertEquals(listOf(log), store().read(chat)?.attachments)
    }

    @Test
    fun aDraftOfAChatThatStartsKnowsItsProjectAfterARestart() = runTest {
        val starts = setOf<DraftKey>(DraftKey.Start("host-a", "new:1", "p-web"), DraftKey.Start("host-a", "new:2", null))
        starts.forEach { store().write(it, full) }
        assertEquals(starts, store().hosts().keys)
        assertEquals(setOf("host-a"), store().hosts().values.toSet())
    }

    @Test
    fun anOldDraftIsDropped() = runTest {
        store().write(chat, full)
        store().write(DraftKey.Project("p-web"), full, host = "host-b")
        assertEquals(mapOf(chat to "host-a", DraftKey.Project("p-web") to "host-b"), store().hosts())
        now += 29L * 24 * 60 * 60 * 1000
        store().write(DraftKey.Home, full)
        assertEquals(setOf(chat, DraftKey.Home, DraftKey.Project("p-web")), store().hosts().keys)

        now += 1L * 24 * 60 * 60 * 1000
        assertNull(store().read(chat))
        assertEquals(setOf<DraftKey>(DraftKey.Home), store().hosts().keys)
        assertEquals("nothing of the old ones is left", 1, dir.listFiles()?.size)
    }

    @Test
    fun aDamagedDraftIsNoDraft() = runTest {
        store().write(chat, full)
        dir.walk().single { it.name == "draft.json" }.writeText("{\"key\":\"chat:host")
        assertNull(store().read(chat))
        assertTrue(dir.listFiles().orEmpty().isEmpty())
    }
}
