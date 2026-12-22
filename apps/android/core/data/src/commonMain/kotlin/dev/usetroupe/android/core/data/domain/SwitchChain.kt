package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.MaterializedAgentSwitch
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TitleSource
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * A conversation that switched agents in place: the old session keeps a durable `agent_switch`
 * marker naming the new one, and the new session's index entry names the old one in
 * `continuedFrom` (`src-tauri/src/acp/manager/history.rs` `record_agent_switch`). The PWA reads it
 * as one chat; these pure rules do the same here:
 * - the handoff prompt's wire framing never shows as the user's message ([stripHandoff]);
 * - the chat draws the earlier session above its own items ([splice], [nextEarlierStep]);
 * - the chat list shows one row per chain, the newest session ([foldChains]);
 * - opening an older session lands on the newest one ([forwardOf]).
 */
object SwitchChain {
    /** Key prefix of the items and markers drawn from an earlier session (`SWITCH_SPLICE_ID_PREFIX`). */
    const val SPLICE_PREFIX: String = "switch-splice:"

    /** The PWA follows at most this many switches when it reopens a chat (`slices/session.ts`). */
    const val MAX_HOPS: Int = 8

    private const val HANDOFF_PREFIX = "# Conversation handoff\n\n"
    private const val HANDOFF_DRAFT_SEPARATOR = "\n\n---\n\n"

    /** What a handoff prompt's first text block holds once its framing is gone. */
    sealed interface HandoffText {
        /** The user's own message, sent after the summary. */
        data class Draft(val text: String) : HandoffText

        /** Only the summary: the prompt has no text of its own. */
        data object Dropped : HandoffText
    }

    /**
     * Strips the `# Conversation handoff\n\n<summary>\n\n---\n\n<draft>` wire framing, exactly as the
     * host does (`session_payload.rs` `strip_handoff_display_text`). Null when [text] is not framed.
     */
    fun stripHandoff(text: String): HandoffText? {
        if (!text.startsWith(HANDOFF_PREFIX)) return null
        val body = text.removePrefix(HANDOFF_PREFIX)
        val separator = body.indexOf(HANDOFF_DRAFT_SEPARATOR)
        if (separator < 0) return HandoffText.Dropped
        val draft = body.substring(separator + HANDOFF_DRAFT_SEPARATOR.length).trim()
        return if (draft.isEmpty()) HandoffText.Dropped else HandoffText.Draft(draft)
    }

    /**
     * A prompt's blocks as the user's message: only the first block can carry the framing
     * (`session_payload.rs` `fold_session_records`). Empty means a summary-only handoff.
     */
    fun displayBlocks(blocks: List<ContentBlock>): List<ContentBlock> {
        val first = blocks.firstOrNull() as? ContentBlock.Text ?: return blocks
        return when (val stripped = stripHandoff(first.text)) {
            null -> blocks
            is HandoffText.Draft -> listOf(first.copy(text = stripped.text)) + blocks.drop(1)
            HandoffText.Dropped -> blocks.drop(1)
        }
    }

    fun marker(record: MaterializedAgentSwitch): SwitchMarker = SwitchMarker(
        key = record.id,
        seq = record.seq,
        fromConfigId = record.fromConfigId,
        toConfigId = record.toConfigId,
        newSessionId = record.newSessionId,
        summaryText = record.summaryText,
        atMs = record.timestamp,
    )

    /**
     * Adds [marker] once: a marker with its key, or with its content, is the same record heard
     * twice (live and in a history page), as `_onAgentSwitch` matches it (`slices/switch.ts`).
     */
    fun upsert(switches: List<SwitchMarker>, marker: SwitchMarker): List<SwitchMarker> {
        val index = switches.indexOfFirst { it.key == marker.key || it.sameRecord(marker) }
        if (index < 0) return switches + marker
        if (switches[index] == marker) return switches
        val known = switches[index]
        val kept = marker.copy(key = known.key, seq = known.seq, atMs = known.atMs.takeIf { it > 0 } ?: marker.atMs)
        return switches.toMutableList().also { it[index] = kept }
    }

    /** Merges a history page's markers into [switches]. */
    fun merge(switches: List<SwitchMarker>, page: List<SwitchMarker>): List<SwitchMarker> =
        page.fold(switches) { acc, marker -> upsert(acc, marker) }

    private fun SwitchMarker.sameRecord(other: SwitchMarker): Boolean =
        toConfigId == other.toConfigId && newSessionId == other.newSessionId && summaryText == other.summaryText

    // ---- the earlier session, drawn above the chat ---------------------------------------------

    /** The next page of the earlier part to fetch. */
    sealed interface EarlierStep {
        val sessionId: SessionId

        /** The first page of an earlier session: its tail. */
        data class Tail(override val sessionId: SessionId) : EarlierStep

        /** An older page of the earlier session already shown. */
        data class Before(override val sessionId: SessionId, val beforeSeq: Long) : EarlierStep
    }

    /**
     * What to fetch once the chat's own log is fully loaded ([TranscriptModel.hasOlder] false), or
     * null when the conversation starts here. The earlier session pages to its start before the
     * one it continues in turn is loaded, so each session's band stays below the one after it.
     */
    fun nextEarlierStep(model: TranscriptModel): EarlierStep? {
        val part = model.earlier
        return when {
            part == null -> model.continuedFrom?.takeIf { it != model.chatId }?.let { EarlierStep.Tail(it) }
            part.hasOlder && part.beforeSeq != null -> EarlierStep.Before(part.sessionId, part.beforeSeq)
            else -> part.continuedFrom
                ?.takeIf { it !in part.visited && part.visited.size <= MAX_HOPS }
                ?.let { EarlierStep.Tail(it) }
        }
    }

    /**
     * Draws a page of the earlier session above [model]'s items. Every item and marker is rekeyed
     * `switch-splice:<session>:<key>`, so it never collides with the chat's own, and moved into a
     * seq band below everything drawn so far: `seq + floor - (session's last seq) - 1`, one offset
     * per session (`spliceSwitchTranscript`, `stores/acp-store/helpers.ts`). A repeated page adds
     * nothing. [limit] is the page size asked for: a tail shorter than it is the whole session
     * (`session_persistence/mod.rs` `session_payload_tail_async` falls back to the full payload).
     */
    fun splice(model: TranscriptModel, step: EarlierStep, payload: MaterializedSessionPayload, limit: Int): TranscriptModel {
        val source = step.sessionId
        val page = TranscriptFold.fromHistory(source, payload)
        val same = model.earlier?.takeIf { it.sessionId == source }
        val offset = same?.seqOffset ?: run {
            val floor = minOf(0L, model.items.minOfOrNull { it.seq } ?: 0L, model.switches.minOfOrNull { it.seq } ?: 0L)
            val top = maxOf(payload.metadata.lastSeq, page.items.maxOfOrNull { it.seq } ?: 0L, page.switches.maxOfOrNull { it.seq } ?: 0L)
            floor - top - 1
        }
        val prefix = "$SPLICE_PREFIX${source.value}:"
        val knownItems = model.items.mapTo(HashSet()) { it.key }
        val items = page.items.map { it.rebased(prefix, offset) }.filter { it.key !in knownItems }
        val knownMarkers = model.switches.mapTo(HashSet()) { it.key }
        val markers = page.switches.map { it.copy(key = prefix + it.key, seq = it.seq + offset) }.filter { it.key !in knownMarkers }
        val oldest = payload.messages.minOfOrNull { it.seq }
        val hasOlder = oldest != null && when (step) {
            is EarlierStep.Tail -> payload.messages.size >= limit
            is EarlierStep.Before -> payload.exhausted != true
        }
        val visited = (model.earlier?.visited ?: setOf(model.chatId)) + source
        return model.copy(
            items = items + model.items,
            switches = markers + model.switches,
            earlier = EarlierPart(
                sessionId = source,
                seqOffset = offset,
                beforeSeq = oldest ?: same?.beforeSeq,
                hasOlder = hasOlder,
                continuedFrom = if (step is EarlierStep.Tail) payload.metadata.continuedFrom else same?.continuedFrom,
                visited = visited,
            ),
        )
    }

    /** The earlier session [sessionId] no longer exists: the chain ends with what is shown. */
    fun endChain(model: TranscriptModel, sessionId: SessionId): TranscriptModel {
        val visited = (model.earlier?.visited ?: setOf(model.chatId)) + sessionId
        val part = model.earlier?.takeIf { it.sessionId == sessionId }
        return model.copy(
            earlier = EarlierPart(
                sessionId = sessionId,
                seqOffset = part?.seqOffset ?: 0,
                beforeSeq = null,
                hasOlder = false,
                continuedFrom = null,
                visited = visited,
            ),
        )
    }

    /**
     * [into] rebuilt from a fresh page or snapshot keeps the earlier part [from] drew, which no
     * page of the chat's own log carries.
     */
    fun keepEarlier(from: TranscriptModel, into: TranscriptModel): TranscriptModel {
        if (from.earlier == null) return into
        val knownItems = into.items.mapTo(HashSet()) { it.key }
        val knownMarkers = into.switches.mapTo(HashSet()) { it.key }
        return into.copy(
            items = from.items.filter { it.spliced && it.key !in knownItems } + into.items,
            switches = from.switches.filter { it.spliced && it.key !in knownMarkers } + into.switches,
            earlier = into.earlier ?: from.earlier,
            continuedFrom = into.continuedFrom ?: from.continuedFrom,
        )
    }

    /**
     * Where opening [model]'s chat should land instead: the session its newest own marker names
     * (`resolveSwitchRedirect`, `stores/acp-store/helpers.ts`). Null when it was never switched
     * away from, or the marker is corrupt.
     */
    fun forwardOf(model: TranscriptModel): SessionId? {
        val last = model.switches.lastOrNull { !it.spliced } ?: return null
        return last.newSessionId.takeIf { it.value.isNotBlank() && it != model.chatId && last.toConfigId.isNotBlank() }
    }

    // ---- the chat list -------------------------------------------------------------------------

    private val UNTITLED = Regex("^Untitled Chat( \\d+)?$")

    /**
     * One row per switch chain: a chat that another continues is hidden, and the newest session's
     * row stands for the whole conversation (`foldEntries`, `lib/session-chain.ts`). The row keeps
     * the newest session's id, so opening it lands on the live session, and takes the first real
     * title walking newest to oldest, the oldest start, the newest activity and the summed message
     * count. [ChatSummary.chainIds] lists the members oldest first. A `continuedFrom` naming a
     * chat the list lacks is a plain row; a cycle keeps every member's row.
     */
    fun foldChains(chats: List<ChatSummary>): List<ChatSummary> {
        val byId = chats.associateBy { it.id }
        val continuerOf = HashMap<SessionId, ChatSummary>()
        for (chat in chats) {
            val source = chat.continuedFrom ?: continue
            if (source == chat.id || source !in byId) continue
            val existing = continuerOf[source]
            if (existing == null || chat.createdAt > existing.createdAt || (chat.createdAt == existing.createdAt && chat.id.value > existing.id.value)) {
                continuerOf[source] = chat
            }
        }
        if (continuerOf.isEmpty()) return chats
        val cycle = cycleMembers(chats, continuerOf)
        val hidden = chats.mapNotNullTo(HashSet()) { chat ->
            chat.id.takeIf { it !in cycle && continuerOf[it]?.let { next -> next.id !in cycle } == true }
        }

        fun ancestors(id: SessionId): List<ChatSummary> {
            val out = ArrayList<ChatSummary>()
            val seen = hashSetOf(id)
            var current = id
            while (true) {
                val source = byId[current]?.continuedFrom ?: break
                if (source in seen || source in cycle || continuerOf[source]?.id != current) break
                val member = byId[source] ?: break
                out.add(0, member)
                seen += source
                current = source
            }
            return out
        }

        return chats.filter { it.id !in hidden }.map { chat ->
            val chain = ancestors(chat.id) + chat
            if (chain.size == 1) return@map chat
            val titled = chain.asReversed().firstOrNull { it.titleSource == TitleSource.LocalAlias || (it.title.isNotBlank() && !UNTITLED.matches(it.title.trim())) }
            chat.copy(
                title = titled?.title ?: chat.title,
                titleSource = titled?.titleSource ?: chat.titleSource,
                createdAt = chain.minOf { it.createdAt },
                updatedAt = chain.maxOf { it.updatedAt },
                messageCount = chain.sumOf { it.messageCount },
                chainIds = chain.map { it.id },
            )
        }
    }

    private fun cycleMembers(chats: List<ChatSummary>, continuerOf: Map<SessionId, ChatSummary>): Set<SessionId> {
        val cycle = HashSet<SessionId>()
        val state = HashMap<SessionId, Boolean>()
        for (chat in chats) {
            if (chat.id in state) continue
            val path = ArrayList<SessionId>()
            var current: SessionId? = chat.id
            while (current != null && current !in state) {
                state[current] = false
                path += current
                current = continuerOf[current]?.id
            }
            if (current != null && state[current] == false) cycle += path.subList(path.indexOf(current), path.size)
            for (node in path) state[node] = true
        }
        return cycle
    }
}

/** Drawn from an earlier session of a switched conversation ([SwitchChain.splice]). */
val TranscriptItem.spliced: Boolean get() = key.startsWith(SwitchChain.SPLICE_PREFIX)

private val SwitchMarker.spliced: Boolean get() = key.startsWith(SwitchChain.SPLICE_PREFIX)

/**
 * The item under an earlier session's key prefix and seq band. Tool ids move too, so a live card
 * never merges into it, and a subagent step's parent id moves with its dispatch.
 */
private fun TranscriptItem.rebased(prefix: String, offset: Long): TranscriptItem = when (this) {
    is TranscriptItem.UserMessage -> copy(key = prefix + key, seq = seq + offset)
    is TranscriptItem.AssistantText -> copy(key = prefix + key, seq = seq + offset)
    is TranscriptItem.Thought -> copy(key = prefix + key, seq = seq + offset)
    is TranscriptItem.ToolCall -> copy(key = prefix + key, seq = seq + offset, toolCallId = prefix + toolCallId, meta = meta?.withParent(prefix))
    is TranscriptItem.Plan -> copy(key = prefix + key, seq = seq + offset)
    is TranscriptItem.Error -> copy(key = prefix + key, seq = seq + offset)
    is TranscriptItem.Permission -> copy(key = prefix + key, seq = seq + offset)
}

/** `_meta.claudeCode.parentToolUseId` under [prefix], as the dispatch's own id is. */
private fun JsonElement.withParent(prefix: String): JsonElement {
    val meta = this as? JsonObject ?: return this
    val claude = meta["claudeCode"] as? JsonObject ?: return this
    val parent = (claude["parentToolUseId"] as? JsonPrimitive)?.takeIf { it.isString }?.content ?: return this
    return JsonObject(meta + ("claudeCode" to JsonObject(claude + ("parentToolUseId" to JsonPrimitive(prefix + parent)))))
}
