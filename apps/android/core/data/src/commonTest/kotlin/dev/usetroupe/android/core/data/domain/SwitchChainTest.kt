package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ChunkRole
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.MaterializedAgentSwitch
import dev.usetroupe.android.core.model.MaterializedChatMessage
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.MaterializedToolCallSummary
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.TitleSource
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/** A chat that switched agents reads as one conversation: its markers, the earlier session above it, one list row. */
class SwitchChainTest : PlatformTest() {
    private val source = SessionId("sess-source")
    private val target = SessionId("sess-target")
    private val agent = AgentId("agent-1")
    private val summary = "# Conversation handoff\n\nYou are taking over a conversation previously handled by Fake Longrun. " +
        "Summary of the prior conversation:\n\nUser: first question\nAgent: first answer"

    private fun text(value: String) = ContentBlock.Text(value)

    private fun message(id: String, role: ChunkRole, text: String, seq: Long, boundary: Boolean = false) =
        MaterializedChatMessage(id, role, if (boundary) emptyList() else listOf(text(text)), streaming = false, timestamp = seq * 1000, seq = seq, handoffBoundary = boundary)

    private fun page(
        id: SessionId,
        messages: List<MaterializedChatMessage>,
        lastSeq: Long = messages.maxOf { it.seq },
        switches: List<MaterializedAgentSwitch>? = null,
        continuedFrom: SessionId? = null,
        exhausted: Boolean? = null,
    ) = MaterializedSessionPayload(
        metadata = SessionPayloadMetadata(id = id, messageCount = messages.size.toLong(), lastSeq = lastSeq, continuedFrom = continuedFrom),
        messages = messages,
        switches = switches,
        exhausted = exhausted,
    )

    private val marker = MaterializedAgentSwitch("switch:seq-3", "fake-longrun", "fake-second", target, summary, timestamp = 3000, seq = 3)

    /** The source: one finished turn, then the switch marker. */
    private val sourcePage = page(
        source,
        listOf(message("turn:t1", ChunkRole.User, "first question", 1), message("snapshot:agent:2", ChunkRole.Agent, "first answer", 2)),
        lastSeq = 3,
        switches = listOf(marker),
    )

    /** The target: the handoff turn, whose user row is the draft alone. */
    private val targetPage = page(
        target,
        listOf(message("turn:t2", ChunkRole.User, "after switch", 1), message("snapshot:agent:2", ChunkRole.Agent, "second answer", 2)),
        continuedFrom = source,
    )

    @Test
    fun stripHandoffKeepsOnlyTheDraftExactlyAsTheHostDoes() {
        assertEquals(SwitchChain.HandoffText.Draft("after switch"), SwitchChain.stripHandoff("$summary\n\n---\n\n  after switch \n"))
        assertEquals(SwitchChain.HandoffText.Dropped, SwitchChain.stripHandoff(summary))
        assertEquals(SwitchChain.HandoffText.Dropped, SwitchChain.stripHandoff("$summary\n\n---\n\n  "))
        assertNull(SwitchChain.stripHandoff("# Conversation handoff! is my heading"), "only the producer's exact prefix is framing")
        assertNull(SwitchChain.stripHandoff("plain prompt"))
    }

    @Test
    fun aLiveHandoffPromptShowsTheDraftAndASummaryOnlyOneIsABoundary() {
        val withDraft = TranscriptFold.apply(
            TranscriptModel(target),
            1,
            SessionEvent.UserPrompt(agent, target, TurnId("t2"), listOf(text("$summary\n\n---\n\nafter switch"), ContentBlock.Text("attached"))),
        )
        val bubble = withDraft.items.single() as TranscriptItem.UserMessage
        assertEquals("after switch\nattached", bubble.text)
        assertFalse(bubble.handoffBoundary)

        val summaryOnly = TranscriptFold.apply(TranscriptModel(target), 1, SessionEvent.UserPrompt(agent, target, TurnId("t3"), listOf(text(summary))))
        val boundary = summaryOnly.items.single() as TranscriptItem.UserMessage
        assertTrue(boundary.handoffBoundary)
        assertEquals("", boundary.text)
        assertEquals(TurnId("t3"), summaryOnly.openTurn, "the handoff turn is still a real turn")
    }

    @Test
    fun aSubagentStepInTheEarlierSessionKeepsItsDispatch() {
        val claude = { parent: String? ->
            buildJsonObject { putJsonObject("claudeCode") { put("toolName", "Task"); parent?.let { put("parentToolUseId", it) } } }
        }
        val calls = listOf(
            MaterializedToolCallSummary("toolu_dispatch", ToolKind.Other, seq = 1, timestamp = 1000, meta = claude(null), restoredSummary = false),
            MaterializedToolCallSummary("toolu_step", ToolKind.Read, seq = 2, timestamp = 2000, meta = claude("toolu_dispatch"), restoredSummary = false),
        )
        val own = TranscriptFold.fromHistory(target, targetPage).copy(hasOlder = false)
        val spliced = SwitchChain.splice(own, SwitchChain.EarlierStep.Tail(source), sourcePage.copy(toolCalls = calls), limit = 50)
        val prefix = "switch-splice:sess-source:"
        val tools = spliced.items.filterIsInstance<TranscriptItem.ToolCall>()
        assertEquals(listOf("${prefix}toolu_dispatch", "${prefix}toolu_step"), tools.map { it.toolCallId })
        val parent = (tools[1].meta as JsonObject)["claudeCode"]!!.jsonObject["parentToolUseId"]!!.jsonPrimitive.content
        assertEquals("${prefix}toolu_dispatch", parent)
        assertEquals("Task", (tools[1].meta as JsonObject)["claudeCode"]!!.jsonObject["toolName"]!!.jsonPrimitive.content)
    }

    @Test
    fun theLiveMarkerAndTheHistoryMarkerAreOneSwitch() {
        val history = TranscriptFold.fromHistory(source, sourcePage.copy(switches = null))
        val live = TranscriptFold.apply(
            history,
            3,
            SessionEvent.AgentSwitched(agent, source, "fake-longrun", "fake-second", target, summary),
            atMs = 99,
        )
        assertEquals(listOf("switch:seq-3"), live.switches.map { it.key })
        val replayed = TranscriptFold.apply(live, 3, SessionEvent.AgentSwitched(agent, source, "fake-longrun", "fake-second", target, summary))
        assertEquals(live.switches, replayed.switches, "a replay adds nothing")
        val merged = SwitchChain.merge(live.switches, TranscriptFold.fromHistory(source, sourcePage).switches)
        assertEquals(1, merged.size)
        assertEquals(99L, merged.single().atMs, "the stamp this device saw stays")
        val renumbered = SwitchChain.upsert(live.switches, live.switches.single().copy(key = "switch:seq-7", seq = 7, atMs = 0))
        assertEquals(listOf("switch:seq-3" to 3L), renumbered.map { it.key to it.seq }, "the same record keeps its key and place")
    }

    @Test
    fun historyCarriesTheMarkersTheBoundaryAndTheChainEdge() {
        val model = TranscriptFold.fromHistory(target, targetPage)
        assertEquals(source, model.continuedFrom)
        val sourceModel = TranscriptFold.fromHistory(source, sourcePage)
        assertEquals(SwitchMarker("switch:seq-3", 3, "fake-longrun", "fake-second", target, summary, 3000), sourceModel.switches.single())
        val boundary = TranscriptFold.fromHistory(target, page(target, listOf(message("turn:t9", ChunkRole.User, "", 1, boundary = true))))
        assertTrue((boundary.items.single() as TranscriptItem.UserMessage).handoffBoundary)
    }

    @Test
    fun theEarlierSessionIsDrawnAboveTheChatInItsOwnKeysAndSeqBand() {
        val own = TranscriptFold.fromHistory(target, targetPage).copy(hasOlder = false)
        val step = SwitchChain.nextEarlierStep(own)
        assertEquals(SwitchChain.EarlierStep.Tail(source), step)

        val spliced = SwitchChain.splice(own, step!!, sourcePage, limit = 50)
        val prefix = "switch-splice:sess-source:"
        assertEquals(
            listOf("${prefix}turn:t1", "${prefix}snapshot:agent:2", "turn:t2", "snapshot:agent:2"),
            spliced.items.map { it.key },
        )
        assertEquals(listOf("${prefix}switch:seq-3"), spliced.switches.map { it.key })
        // Old turns, then the marker, then the chat's own turns, by seq.
        val order = (spliced.items.map { it.key to it.seq } + spliced.switches.map { it.key to it.seq }).sortedBy { it.second }.map { it.first }
        assertEquals(listOf("${prefix}turn:t1", "${prefix}snapshot:agent:2", "${prefix}switch:seq-3", "turn:t2", "snapshot:agent:2"), order)
        assertTrue(spliced.items.take(2).all { it.seq < 0 && it.spliced })
        assertFalse(spliced.earlier!!.hasOlder, "a tail shorter than the page is the whole session")
        assertNull(SwitchChain.nextEarlierStep(spliced))
        assertFalse(spliced.canLoadOlder)

        assertEquals(spliced, SwitchChain.splice(spliced, SwitchChain.EarlierStep.Tail(source), sourcePage, limit = 50).copy(earlier = spliced.earlier), "a repeated page adds nothing")
        assertNull(SwitchChain.forwardOf(spliced), "the earlier session's marker is not a redirect")
        assertEquals(target, SwitchChain.forwardOf(TranscriptFold.fromHistory(source, sourcePage)))
    }

    @Test
    fun aLongEarlierSessionPagesToItsStartThenTheSessionBeforeIt() {
        val own = TranscriptFold.fromHistory(target, targetPage).copy(hasOlder = false)
        val sourceTail = sourcePage.copy(
            messages = sourcePage.messages.drop(1),
            metadata = sourcePage.metadata.copy(continuedFrom = SessionId("sess-first")),
        )
        val tail = SwitchChain.splice(own, SwitchChain.EarlierStep.Tail(source), sourceTail, limit = 1)
        assertEquals(SwitchChain.EarlierStep.Before(source, 2), SwitchChain.nextEarlierStep(tail))

        val before = page(source, listOf(sourcePage.messages[0]), lastSeq = 1, exhausted = true)
        val paged = SwitchChain.splice(tail, SwitchChain.EarlierStep.Before(source, 2), before, limit = 1)
        assertEquals("switch-splice:sess-source:turn:t1", paged.items.first().key)
        assertTrue(paged.items.first().seq < paged.items[1].seq, "one offset per session keeps its order")
        assertEquals(SwitchChain.EarlierStep.Tail(SessionId("sess-first")), SwitchChain.nextEarlierStep(paged))

        val cycle = paged.copy(earlier = paged.earlier!!.copy(continuedFrom = target))
        assertNull(SwitchChain.nextEarlierStep(cycle), "a corrupt cycle stops at a session already shown")
        assertNull(SwitchChain.nextEarlierStep(SwitchChain.endChain(paged, SessionId("sess-first"))))
    }

    @Test
    fun aSnapshotOrAFreshTailKeepsTheEarlierSession() {
        val own = TranscriptFold.fromHistory(target, targetPage).copy(hasOlder = false)
        val spliced = SwitchChain.splice(own, SwitchChain.EarlierStep.Tail(source), sourcePage, limit = 50)
        val snapshot = TranscriptFold.fromSnapshot(spliced, "e2", 1, listOf(1L to SessionEvent.UserPrompt(agent, target, TurnId("t2"), listOf(text("after switch")))))
        assertEquals(listOf("switch-splice:sess-source:turn:t1", "switch-splice:sess-source:snapshot:agent:2", "turn:t2"), snapshot.items.map { it.key })
        assertEquals(1, snapshot.switches.size)

        val refreshed = SwitchChain.keepEarlier(spliced, TranscriptFold.fromHistory(target, targetPage))
        assertEquals(spliced.items.map { it.key }, refreshed.items.map { it.key })
        assertEquals(spliced.earlier, refreshed.earlier)
    }

    private fun row(id: String, title: String, createdAt: Long, continuedFrom: String? = null, source: TitleSource? = null) = ChatSummary(
        id = SessionId(id),
        projectId = null,
        title = title,
        titleSource = source,
        createdAt = createdAt,
        updatedAt = createdAt + 10,
        cwd = "/w",
        status = PersistedSessionStatus("idle"),
        messageCount = 2,
        continuedFrom = continuedFrom?.let(::SessionId),
    )

    @Test
    fun aSwitchedChatIsOneRowThatStandsForTheWholeChain() {
        val folded = SwitchChain.foldChains(listOf(row("a", "first question", 1), row("b", "after switch", 5, continuedFrom = "a"), row("c", "other", 3)))
        assertEquals(listOf("b", "c"), folded.map { it.id.value })
        val chain = folded.first()
        assertEquals("after switch", chain.title)
        assertEquals(listOf(SessionId("a"), SessionId("b")), chain.chainIds)
        assertEquals(1L, chain.createdAt)
        assertEquals(15L, chain.updatedAt)
        assertEquals(4L, chain.messageCount)
        assertTrue(folded[1].chainIds.isEmpty())
    }

    @Test
    fun anUntitledNewestSessionTakesTheEarlierTitle() {
        val folded = SwitchChain.foldChains(listOf(row("a", "first question", 1), row("b", "Untitled Chat 2", 5, continuedFrom = "a")))
        assertEquals("first question", folded.single().title)
        val named = SwitchChain.foldChains(listOf(row("a", "first", 1), row("b", "Untitled Chat", 5, continuedFrom = "a", source = TitleSource.LocalAlias)))
        assertEquals("Untitled Chat", named.single().title, "a name the user typed is real")
    }

    @Test
    fun aCycleOrAMissingSourceKeepsEveryRow() {
        assertEquals(2, SwitchChain.foldChains(listOf(row("a", "x", 1, continuedFrom = "b"), row("b", "y", 2, continuedFrom = "a"))).size)
        val orphan = SwitchChain.foldChains(listOf(row("b", "y", 2, continuedFrom = "gone")))
        assertEquals(listOf("b"), orphan.map { it.id.value })
        assertTrue(orphan.single().chainIds.isEmpty())
    }

    @Test
    fun aForkKeepsTheNewestContinuer() {
        val folded = SwitchChain.foldChains(listOf(row("a", "x", 1), row("b", "older fork", 2, continuedFrom = "a"), row("c", "newer fork", 3, continuedFrom = "a")))
        assertEquals(setOf("b", "c"), folded.map { it.id.value }.toSet())
        assertEquals(listOf(SessionId("a"), SessionId("c")), folded.first { it.id.value == "c" }.chainIds)
        assertTrue(folded.first { it.id.value == "b" }.chainIds.isEmpty())
    }
}
