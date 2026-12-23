package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.composePrompt
import dev.usetroupe.android.core.data.composer.composerWireText
import dev.usetroupe.android.core.data.composer.findSlashTrigger
import dev.usetroupe.android.core.data.composer.promptCopyText
import dev.usetroupe.android.core.data.composer.promptPreviewText
import dev.usetroupe.android.core.data.composer.resendPrompt
import dev.usetroupe.android.core.data.composer.SkillRef
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.TroupeJson
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The phone's composer against the PWA's: `composer/vectors.json` holds what the TypeScript composer
 * sends for each draft (`bun apps/android/tools/composer-vectors/gen.ts` regenerates it). The same
 * picks go through the phone's own menus reducer and draft here, and the JSON of every block must match.
 */
class ComposerVectorsTest {
    private val vectors: JsonObject = checkNotNull(javaClass.classLoader?.getResourceAsStream("composer/vectors.json")) {
        "composer/vectors.json is missing from the test resources"
    }.bufferedReader(Charsets.UTF_8).use { TroupeJson.parseToJsonElement(it.readText()).jsonObject }

    private val skillPaths = vectors.list("skills").associate { it.string("name") to it.string("path") }

    @Test
    fun `a draft made by picking sends what the PWA sends`() {
        val sends = vectors.list("sends")
        assertTrue("expected the generated sends, found ${sends.size}", sends.size >= 70)
        for (vector in sends) {
            val name = vector.string("name")
            val draft = play(vector.list("steps")).copy(attachments = attachments(vector))
            assertEquals("$name: display text", vector.string("display"), draft.displayText())
            assertEquals("$name: send", vector.getValue("send"), json(draft.prompt()))
        }
    }

    @Test
    fun `a prompt from another client sends the same again and comes back whole from Edit`() {
        for (vector in vectors.list("displays")) {
            val name = vector.string("name")
            val display = vector.string("display")
            assertEquals("$name: send", vector.getValue("send"), json(composePrompt(display, attachments(vector), skillPaths)))
            // A pill the phone does not know is words from then on, on both clients.
            if (!name.startsWith("unknown tool")) assertEquals("$name: edit", display, ComposerDraft.fromDisplay(display).displayText())
        }
    }

    @Test
    fun `queue rows and Copy read as they do in the PWA`() {
        for (vector in vectors.list("sends") + vectors.list("displays")) {
            val name = vector.string("name")
            assertEquals("$name: preview", vector.string("preview"), promptPreviewText(vector.string("display")))
            assertEquals("$name: copy", vector.string("copy"), promptCopyText(vector.string("display")))
        }
    }

    @Test
    fun `the wire text matches for pills only the PWA can make`() {
        for (vector in vectors.list("wireTexts")) {
            val display = vector.string("display")
            val skills = skillPaths.filterKeys { "\uE000$it\uE001" in display }.map { SkillRef(it.key, it.value) }
            assertEquals(vector.string("name"), vector.string("wire"), composerWireText(display, skills))
        }
    }

    @Test
    fun `Retry sends the wire the PWA's Retry sends and keeps the bubble`() {
        for (vector in vectors.list("retries")) {
            val name = vector.string("name")
            val display = vector.getValue("display").jsonArray
            val prompt = (resendPrompt(TroupeJson.decodeFromJsonElement(BLOCKS, display), skillPaths) as ComposeResult.Ready).prompt
            // Plain text goes out as `text`, which the host makes the same single block of.
            val wire = prompt.blocks?.wire ?: listOf(ContentBlock.Text(prompt.text))
            assertEquals("$name: wire", vector.getValue("wire"), TroupeJson.encodeToJsonElement(BLOCKS, wire))
            prompt.blocks?.let { assertEquals("$name: display", display, TroupeJson.encodeToJsonElement(BLOCKS, it.display.orEmpty())) }
        }
    }

    /** The draft after the vector's steps, picked through the menus the way a tap does. */
    private fun play(steps: List<JsonObject>): ComposerDraft {
        val assist = ComposerAssist(canMention = true)
        return steps.fold(ComposerDraft()) { draft, step ->
            when (val action = step.string("do")) {
                "type" -> {
                    val typed = step.string("text")
                    val at = draft.selectionStart
                    draft.withText(draft.text.substring(0, at) + typed + draft.text.substring(at), at + typed.length)
                }
                "before" -> draft.withText(draft.text, draft.text.indexOf(step.string("text")))
                "file" -> assist.reduce(draft, AssistEvent.PickFile(FileMention(step.string("display"), step.string("absPath")))).draft
                else -> {
                    val name = step.string("name")
                    val item = if (action == "skill") SlashItem.Skill(name, "", skillPaths.getValue(name)) else SlashItem.Command(name, "")
                    val trigger = checkNotNull(findSlashTrigger(draft.triggerText, draft.selectionStart)) { "no slash word for $name" }
                    assist.reduce(draft, AssistEvent.PickSlash(item, trigger)).draft
                }
            }
        }
    }

    private fun attachments(vector: JsonObject): List<PendingAttachment> = vector.list("attachments").mapIndexed { i, a ->
        when (a.string("kind")) {
            "image" -> PendingAttachment.Image("a$i", a.string("name"), a.string("mimeType"), a.string("data"))
            else -> PendingAttachment.TextFile("a$i", a.string("name"), a.string("mimeType"), a.string("text"))
        }
    }

    /** The result in `ComposerSend`'s own shape. */
    private fun json(result: ComposeResult): JsonElement = when (result) {
        ComposeResult.Empty -> JsonNull
        is ComposeResult.MissingSkill -> error(result.message)
        is ComposeResult.Ready -> buildJsonObject {
            val blocks = result.prompt.blocks
            put("kind", if (blocks == null) "text" else "blocks")
            if (blocks == null) {
                put("text", result.prompt.text)
            } else {
                put("wire", TroupeJson.encodeToJsonElement(BLOCKS, blocks.wire))
                blocks.display?.let { put("display", TroupeJson.encodeToJsonElement(BLOCKS, it)) }
            }
        }
    }

    private fun JsonObject.string(key: String): String = getValue(key).jsonPrimitive.content

    private fun JsonObject.list(key: String): List<JsonObject> = getValue(key).jsonArray.map { it.jsonObject }

    private companion object {
        val BLOCKS = ListSerializer(ContentBlock.serializer())
    }
}
