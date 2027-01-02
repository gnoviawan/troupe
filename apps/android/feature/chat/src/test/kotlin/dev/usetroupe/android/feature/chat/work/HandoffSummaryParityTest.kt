package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The Kotlin handoff builder against `components/chat/handoff-summary.ts` itself: every vector in
 * `handoff/vectors.json` is the TypeScript output for its input
 * (`bun apps/android/tools/handoff-vectors/gen.ts` regenerates them).
 */
class HandoffSummaryParityTest {
    private val vectors: List<JsonObject> = run {
        val stream = checkNotNull(javaClass.classLoader?.getResourceAsStream("handoff/vectors.json")) {
            "handoff/vectors.json is missing from the test resources"
        }
        val text = stream.bufferedReader(Charsets.UTF_8).use { it.readText() }
        Json.parseToJsonElement(text).jsonObject.getValue("vectors").jsonArray.map { it.jsonObject }
    }

    @Test
    fun everyVectorMatchesTheTypeScriptBuilder() {
        assertTrue("expected the generated vectors, found ${vectors.size}", vectors.size >= 50)
        for (vector in vectors) {
            val name = vector.string("name")
            val input = vector.getValue("input").jsonObject
            val expected = vector.getValue("expected").jsonObject
            val result = Handoff.build(
                messages = input.array("messages").map { message(it.jsonObject) },
                toolCalls = input.array("toolCalls").map { toolCall(it.jsonObject) },
                agentName = input.stringOrNull("agentName"),
                pendingText = input.string("pendingText"),
                maxTurns = input["maxTurns"]?.jsonPrimitive?.intOrNull,
            )
            assertEquals("$name: summaryText", expected.string("summaryText"), result.summaryText)
            assertEquals("$name: wireBlocks", expected.blocks("wireBlocks"), result.wireBlocks)
            assertEquals("$name: displayBlocks", expected.blocks("displayBlocks"), result.displayBlocks)
            val pendingWire = input["pendingWire"]
            if (pendingWire != null && pendingWire !is JsonNull) {
                assertEquals(
                    "$name: blocksWire",
                    expected.blocks("blocksWire"),
                    Handoff.wireWithBlocks(result.summaryText, pendingWire.jsonArray.map { contentBlock(it.jsonObject) }),
                )
            }
        }
    }

    @Test
    fun wireFramesTheSummaryThenTheDraft() {
        val result = Handoff.build(
            messages = listOf(text(MessageRole.User, 1, "fix the bug"), text(MessageRole.Agent, 2, "fixed")),
            toolCalls = emptyList(),
            agentName = "Codex",
            pendingText = "  add a test  ",
        )
        val summary = "# Conversation handoff\n\n" +
            "You are taking over a conversation previously handled by Codex. Summary of the prior conversation:\n\n" +
            "User: fix the bug\nAgent: fixed"
        assertEquals(summary, result.summaryText)
        assertEquals(listOf(ContentBlock.Text("$summary\n\n---\n\nadd a test")), result.wireBlocks)
        assertEquals(listOf(ContentBlock.Text("add a test")), result.displayBlocks)
    }

    @Test
    fun displayKeepsTheDraftTokensWhileTheWireDropsThem() {
        val result = Handoff.build(
            messages = listOf(text(MessageRole.User, 1, "go")),
            toolCalls = emptyList(),
            agentName = null,
            pendingText = "run \uE000lint\uE001",
        )
        assertEquals(listOf(ContentBlock.Text("run \uE000lint\uE001")), result.displayBlocks)
        val wire = (result.wireBlocks.single() as ContentBlock.Text).text
        assertTrue(wire, wire.endsWith("\n\n---\n\nrun (lint)"))
        assertTrue(wire, wire.contains("previously handled by the previous agent."))
    }

    @Test
    fun noTranscriptSendsTheDraftAlone() {
        val result = Handoff.build(emptyList(), emptyList(), "Codex", "\uFEFF hi \u3000")
        assertEquals("", result.summaryText)
        assertEquals(listOf(ContentBlock.Text("hi")), result.wireBlocks)
        assertEquals(listOf(ContentBlock.Text("hi")), result.displayBlocks)
        assertEquals(HandoffSummary("", emptyList(), emptyList()), Handoff.build(emptyList(), emptyList(), null, " \n"))
    }

    @Test
    fun structuredDraftKeepsItsBlocksBehindTheSummary() {
        val image = ContentBlock.Image(data = "aGk=", mimeType = "image/png")
        val draft = listOf(ContentBlock.Text("see \uE006a.ts\u001F/r/a.ts\uE007\u2007"), image)
        assertEquals(
            listOf(ContentBlock.Text("summary"), ContentBlock.Text("see (a.ts)"), image),
            Handoff.wireWithBlocks("summary", draft),
        )
        assertEquals(listOf(ContentBlock.Text("see (a.ts)"), image), Handoff.wireWithBlocks("", draft))
    }

    private fun text(role: MessageRole, seq: Long, body: String) =
        HandoffMessage(role = role, blocks = listOf(MessageBlock.Text(body)), timestamp = seq * 10, seq = seq)

    private fun message(o: JsonObject) = HandoffMessage(
        role = when (val role = o.string("role")) {
            "user" -> MessageRole.User
            "agent" -> MessageRole.Agent
            "thought" -> MessageRole.Thought
            else -> error("unknown role $role")
        },
        blocks = o.array("blocks").map {
            val block = it.jsonObject
            when (val type = block.string("type")) {
                "text" -> MessageBlock.Text(block.string("text"))
                else -> MessageBlock.Media(type)
            }
        },
        timestamp = o.getValue("timestamp").jsonPrimitive.longOrNull ?: 0L,
        seq = o["seq"]?.jsonPrimitive?.longOrNull,
        streaming = o.getValue("streaming").jsonPrimitive.boolean,
        subagentUpdate = o.getValue("subagentUpdate").jsonPrimitive.boolean,
    )

    private fun toolCall(o: JsonObject) = WorkToolCall(
        toolCallId = o.string("toolCallId"),
        title = o.stringOrNull("title"),
        kind = o.stringOrNull("kind")?.let { ToolKind(it) },
        status = o.stringOrNull("status")?.let { ToolCallStatus(it) },
        content = o.array("content").map {
            val item = it.jsonObject
            check(item.string("type") == "diff") { "vectors carry diff content only" }
            ToolCallContent.Diff(path = item.string("path"), oldText = item.stringOrNull("oldText"), newText = item.string("newText"))
        },
        locations = o.array("locations").map {
            val location = it.jsonObject
            ToolCallLocation(location.string("path"), location["line"]?.jsonPrimitive?.intOrNull)
        },
        rawInput = o.element("rawInput"),
        meta = o.element("meta"),
        timestamp = o["timestamp"]?.jsonPrimitive?.longOrNull,
        seq = o["seq"]?.jsonPrimitive?.longOrNull,
        planTool = o.getValue("planTool").jsonPrimitive.boolean,
    )

    private fun contentBlock(o: JsonObject): ContentBlock = when (val type = o.string("type")) {
        "text" -> ContentBlock.Text(o.string("text"), annotations = o.element("annotations"))
        "image" -> ContentBlock.Image(data = o.string("data"), mimeType = o.string("mimeType"))
        "resource_link" -> ContentBlock.ResourceLink(uri = o.string("uri"), name = o.string("name"))
        else -> error("unmapped block type $type")
    }

    private fun JsonObject.blocks(key: String): List<ContentBlock> = array(key).map { contentBlock(it.jsonObject) }

    private fun JsonObject.array(key: String): JsonArray = getValue(key).jsonArray

    private fun JsonObject.element(key: String): JsonElement? = this[key]?.takeUnless { it is JsonNull }

    private fun JsonObject.string(key: String): String = checkNotNull(stringOrNull(key)) { "missing string $key" }

    private fun JsonObject.stringOrNull(key: String): String? = this[key]?.jsonPrimitive?.contentOrNull
}
