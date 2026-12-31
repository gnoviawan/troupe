package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.HandoffBuilder
import dev.usetroupe.android.core.data.domain.HandoffPrompt
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.feature.chat.work.Handoff
import dev.usetroupe.android.feature.chat.work.HandoffMessage

/**
 * The switch's handoff prompt from the phone's transcript, the way `slices/switch.ts` composes it
 * (`:299-345`): a plain-text draft rides in the builder's one text block (summary, `---`, draft);
 * a structured draft keeps its blocks behind the summary as its own block. The user bubble is the
 * draft as the composer built it, never the summary.
 */
object HandoffMapping : HandoffBuilder {
    private const val DRAFT_SEPARATOR = "\n\n---\n\n"

    override fun build(transcript: TranscriptModel, fromAgentName: String?, draft: OutgoingPrompt): HandoffPrompt {
        val messages = WorkMapping.messages(transcript).map {
            HandoffMessage(it.role, it.blocks, it.timestamp, it.seq, it.streaming)
        }
        val summary = Handoff.build(messages, WorkMapping.toolCalls(transcript), fromAgentName, draft.text)
        val structured = draft.blocks?.wire?.takeIf { it.isNotEmpty() }
        val wire = if (structured != null) Handoff.wireWithBlocks(summary.summaryText, structured) else summary.wireBlocks
        return HandoffPrompt(summary.summaryText, wire, displayOf(draft))
    }

    /** The owed handoff: a summary built at switch time, in front of the first message typed after it. */
    override fun prefix(summaryText: String, draft: OutgoingPrompt): HandoffPrompt {
        val structured = draft.blocks?.wire?.takeIf { it.isNotEmpty() }
        val wire = if (structured != null) {
            Handoff.wireWithBlocks(summaryText, structured)
        } else {
            val pending = Handoff.sanitizeWireBlocks(listOf(ContentBlock.Text(draft.text)))
                .filterIsInstance<ContentBlock.Text>().joinToString("") { it.text }.trim()
            val text = listOf(summaryText, pending).filter { it.isNotEmpty() }.joinToString(DRAFT_SEPARATOR)
            if (text.isEmpty()) emptyList() else listOf(ContentBlock.Text(text))
        }
        return HandoffPrompt(summaryText, wire, displayOf(draft))
    }

    /** `pendingDisplayBlocks` (`switch.ts:310-315`): the composer's display pair, else the typed text. */
    private fun displayOf(draft: OutgoingPrompt): List<ContentBlock> {
        val blocks = draft.blocks
        if (blocks != null) return blocks.display?.takeIf { it.isNotEmpty() } ?: blocks.wire
        return if (draft.text.isBlank()) emptyList() else listOf(ContentBlock.Text(draft.text))
    }
}
