package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.data.composer.collapseJsWhitespace
import dev.usetroupe.android.core.data.composer.jsTrim
import dev.usetroupe.android.core.data.composer.sanitizeDisplayText
import dev.usetroupe.android.core.data.composer.serializeSelectionContexts
import dev.usetroupe.android.core.model.ContentBlock

/** One old-session message as the handoff summary reads it (`ChatMessage`, `stores/acp-store/types.ts`). */
data class HandoffMessage(
    val role: MessageRole,
    val blocks: List<MessageBlock>,
    val timestamp: Long = 0,
    val seq: Long? = null,
    val streaming: Boolean = false,
    /** A subagent's report posted as a user-role message: it reads as agent text, not a new turn. */
    val subagentUpdate: Boolean = false,
)

/** `HandoffSummaryResult` (`components/chat/handoff-summary.ts`). */
data class HandoffSummary(
    /** Header, preamble and capped turns; never the draft. "" when the transcript yields nothing. */
    val summaryText: String,
    /** The new session's first prompt: one text block, summary and sanitized draft joined. */
    val wireBlocks: List<ContentBlock>,
    /** The user bubble: the trimmed draft with its tokens intact, or nothing. */
    val displayBlocks: List<ContentBlock>,
)

/**
 * The mid-chat agent switch's handoff prompt, ported byte for byte from
 * `components/chat/handoff-summary.ts` (`buildHandoffSummary`, `sanitizeHandoffWireBlocks`).
 * ACP `session/new` takes no context, so the prior conversation reaches the new agent as a bounded
 * summary in its first prompt. Parity is pinned by `HandoffSummaryParityTest` against vectors the
 * TypeScript builder generates (`apps/android/tools/handoff-vectors`).
 */
object Handoff {
    const val DEFAULT_MAX_TURNS: Int = 12

    private const val HEADER = "# Conversation handoff"
    private const val DRAFT_SEPARATOR = "\n\n---\n\n"
    private const val GENERIC_AGENT_LABEL = "the previous agent"
    private const val ATTACHMENT_ONLY = "[shared an attachment]"
    private const val TRUNCATED_MARKER = "[… summary truncated …]"
    private const val MAX_BODY_CHARS = 4000
    private const val MAX_FRAGMENT_CHARS = 200

    fun build(
        messages: List<HandoffMessage>,
        toolCalls: List<WorkToolCall>,
        agentName: String?,
        pendingText: String,
        maxTurns: Int? = null,
    ): HandoffSummary {
        val turnCap = if (maxTurns == null || maxTurns < 1) DEFAULT_MAX_TURNS else maxTurns
        val body = transcriptBody(messages, toolCalls, turnCap)
        val agentLabel = sanitizeFragment(agentName ?: "").jsTrim().ifEmpty { GENERIC_AGENT_LABEL }
        val summaryText = if (body.isEmpty()) {
            ""
        } else {
            "$HEADER\n\nYou are taking over a conversation previously handled by $agentLabel. " +
                "Summary of the prior conversation:\n\n$body"
        }
        val pendingDisplay = pendingText.jsTrim()
        val pendingWire = sanitizeWireText(pendingText).jsTrim()
        val wireText = when {
            summaryText.isNotEmpty() && pendingWire.isNotEmpty() -> summaryText + DRAFT_SEPARATOR + pendingWire
            summaryText.isNotEmpty() -> summaryText
            else -> pendingWire
        }
        return HandoffSummary(
            summaryText = summaryText,
            wireBlocks = if (wireText.isEmpty()) emptyList() else listOf(ContentBlock.Text(wireText)),
            displayBlocks = if (pendingDisplay.isEmpty()) emptyList() else listOf(ContentBlock.Text(pendingDisplay)),
        )
    }

    /**
     * The first prompt for a structured draft (pills, attachments): the summary as its own text
     * block, then the draft's blocks swept by [sanitizeWireBlocks] (`stores/acp-store/slices/switch.ts`).
     * A plain-text draft uses [HandoffSummary.wireBlocks] instead.
     */
    fun wireWithBlocks(summaryText: String, pendingWire: List<ContentBlock>): List<ContentBlock> {
        val swept = sanitizeWireBlocks(pendingWire)
        return if (summaryText.isEmpty()) swept else listOf(ContentBlock.Text(summaryText)) + swept
    }

    /** Text blocks lose every token sentinel (and their annotations); other blocks pass through. */
    fun sanitizeWireBlocks(blocks: List<ContentBlock>): List<ContentBlock> =
        blocks.map { if (it is ContentBlock.Text) ContentBlock.Text(sanitizeWireText(it.text)) else it }

    private fun isTokenNoise(c: Char): Boolean = c in '\uE000'..'\uE007' || c == '\u001F' || c == '\u2007'

    /** Readable token forms, then any malformed sentinel, separator or padding left over is dropped. */
    private fun sanitizeWireText(value: String): String =
        sanitizeDisplayText(serializeSelectionContexts(value)).filterNot(::isTokenNoise)

    /** One summary line per fragment, so a newline inside one cannot break the line grammar. */
    private fun sanitizeFragment(value: String): String = sanitizeWireText(value).collapseJsWhitespace()

    private fun truncateFragment(value: String): String =
        if (value.length <= MAX_FRAGMENT_CHARS) value else value.substring(0, MAX_FRAGMENT_CHARS) + "…"

    private sealed interface Item {
        class Message(val message: HandoffMessage) : Item
        class Tool(val call: WorkToolCall) : Item
    }

    private class Stamped(val item: Item, val seq: Long?, val ts: Long, val order: Int)

    /** Equal seqs compare equal, so the stable sort keeps input order there (`a.seq - b.seq`). */
    private val ARRIVAL = Comparator<Stamped> { a, b ->
        val aSeq = a.seq
        val bSeq = b.seq
        when {
            (aSeq != null) != (bSeq != null) -> if (aSeq != null) 1 else -1
            aSeq != null && bSeq != null -> aSeq.compareTo(bSeq)
            a.ts != b.ts -> a.ts.compareTo(b.ts)
            else -> a.order.compareTo(b.order)
        }
    }

    private fun mergeByArrival(messages: List<HandoffMessage>, toolCalls: List<WorkToolCall>): List<Item> {
        val stamped = ArrayList<Stamped>(messages.size + toolCalls.size)
        messages.forEachIndexed { i, message ->
            stamped += Stamped(Item.Message(message), message.seq, message.timestamp, i)
        }
        toolCalls.forEachIndexed { i, call ->
            if (!call.planTool) stamped += Stamped(Item.Tool(call), call.seq, call.timestamp ?: 0L, 1000 + i)
        }
        return stamped.sortedWith(ARRIVAL).map { it.item }
    }

    private fun messageText(message: HandoffMessage): String {
        val text = message.blocks.filterIsInstance<MessageBlock.Text>().joinToString("") { it.text }
        return sanitizeFragment(if (message.role == MessageRole.Agent) stripTermulPlanFences(text) else text).jsTrim()
    }

    private fun toolOneLiner(call: WorkToolCall): String {
        val summary = describeToolCall(call)
        val parts = listOfNotNull(summary.verb, summary.primary, summary.detail).filter { it.jsTrim().isNotEmpty() }
        return truncateFragment(sanitizeFragment(parts.joinToString(" ")).jsTrim())
    }

    /** One user-to-user turn: the opening user text, if any, then agent and tool lines in arrival order. */
    private class Turn(val userText: String?) {
        val lines = ArrayList<String>()
    }

    private fun partitionTurns(items: List<Item>): List<Turn> {
        val turns = ArrayList<Turn>()
        var current: Turn? = null
        fun openTurn(): Turn = current ?: Turn(null).also {
            turns += it
            current = it
        }
        for (item in items) {
            when (item) {
                is Item.Tool -> if (item.call.kind?.value != "think") {
                    val oneLiner = toolOneLiner(item.call)
                    if (oneLiner.isNotEmpty()) openTurn().lines += "- $oneLiner"
                }
                is Item.Message -> {
                    val message = item.message
                    if (message.role == MessageRole.Thought || message.streaming) continue
                    val text = truncateFragment(messageText(message))
                    if (message.role == MessageRole.User && !message.subagentUpdate) {
                        val userText = when {
                            text.isNotEmpty() -> text
                            message.blocks.any { it !is MessageBlock.Text } -> ATTACHMENT_ONLY
                            else -> null
                        }
                        current = Turn(userText).also { turns += it }
                    } else if (text.isNotEmpty()) {
                        openTurn().lines += "Agent: $text"
                    }
                }
            }
        }
        return turns.filter { it.userText != null || it.lines.isNotEmpty() }
    }

    private fun turnSection(turn: Turn): String =
        (listOfNotNull(turn.userText?.let { "User: $it" }) + turn.lines).joinToString("\n")

    private fun transcriptBody(messages: List<HandoffMessage>, toolCalls: List<WorkToolCall>, maxTurns: Int): String {
        val turns = partitionTurns(mergeByArrival(messages, toolCalls))
        val capped = if (turns.size > maxTurns) turns.subList(turns.size - maxTurns, turns.size) else turns
        // The first user message anchors intent when the cap drops its turn; the omission line
        // counts only the turns neither kept nor anchored.
        val frontMatter = ArrayList<String>()
        if (turns.size > maxTurns) {
            val firstUser = turns.indexOfFirst { it.userText != null }
            val anchorDropped = firstUser >= 0 && firstUser < turns.size - capped.size
            if (anchorDropped) frontMatter += "User: ${turns[firstUser].userText}"
            val dropped = turns.size - capped.size - (if (anchorDropped) 1 else 0)
            if (dropped > 0) frontMatter += "[… $dropped earlier turn${if (dropped == 1) "" else "s"} omitted …]"
        }
        return fitBodyBudget(frontMatter, capped.map(::turnSection))
    }

    /**
     * Over budget, the front matter and the first `User:` line stay pinned and the newest lines
     * fill the rest behind a truncation marker (`fitBodyBudget`).
     */
    private fun fitBodyBudget(frontMatter: List<String>, turnSections: List<String>): String {
        val whole = (frontMatter + turnSections).joinToString("\n\n")
        if (whole.length <= MAX_BODY_CHARS) return whole

        val turnLines = turnSections.flatMap { it.split('\n') }
        val firstUser = turnLines.indexOfFirst { it.startsWith("User: ") }
        val pinned = if (firstUser >= 0) frontMatter + turnLines[firstUser] else frontMatter
        val rest = turnLines.filterIndexed { i, _ -> i != firstUser }

        val kept = ArrayList<String>()
        for (line in rest.asReversed()) {
            val candidate = (pinned + TRUNCATED_MARKER + line + kept).joinToString("\n")
            if (candidate.length > MAX_BODY_CHARS) break
            kept.add(0, line)
        }
        val marker = if (kept.size < rest.size) listOf(TRUNCATED_MARKER) else emptyList()
        return (listOf(pinned.joinToString("\n")) + marker + kept).joinToString("\n")
    }
}
