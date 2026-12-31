package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import dev.usetroupe.android.feature.chat.transcript.AgentWorkItem
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow

/**
 * The payload this unit puts in the transcript's [TranscriptRow.AgentWork] slot: one grouped work
 * row ([TurnActivityItem], a top-level tool card or thought group) with where its turn stands.
 */
@Immutable
data class WorkTranscriptItem(
    val item: TurnTimelineItem,
    val parentTurn: ParentTurn,
    val statusLine: String? = null,
    /** The user stopped this turn: its running steps read "Stopped" and a notice follows them. */
    val stopped: Boolean = false,
    /** The turn goes on when somebody answers: until then nothing works, so no row counts its time. */
    val waiting: Boolean = false,
) : AgentWorkItem

/**
 * The transcript rows for the work items of a grouped timeline ([groupTurnActivity]), keyed as the
 * grouping keys them. Messages and dividers stay with the transcript unit and are skipped.
 */
fun workTranscriptRows(items: List<TurnTimelineItem>): List<TranscriptRow.AgentWork> {
    val unanswered = latestUnansweredTurn(items)
    return items.mapNotNull { item ->
        val parent = when (item) {
            is TurnActivityItem -> activityParentTurn(items, item)
            is TimelineItem.Tool, is TimelineItem.ThoughtGroup -> ParentTurn.Ended
            else -> return@mapNotNull null
        }
        TranscriptRow.AgentWork(key = item.key, work = WorkTranscriptItem(item, parent), reply = unanswered?.replyUnder(item))
    }
}

/** What the icons under this turn copy and share, when [item] is the turn's last activity. */
fun UnansweredTurn.replyUnder(item: TurnTimelineItem): TranscriptRow.Assistant? {
    if (item.key != key) return null
    return TranscriptRow.Assistant(key = key, messageId = messages.last().id, markdown = text, lastReply = true, amongSteps = true)
}

/**
 * Draws a transcript work row: pass as `ChatTranscriptScreen(agentWork = { TranscriptWorkRow(it) })`
 * inside [ChatWorkScreen], which provides [LocalWorkEnvironment]. [narration] is the transcript's
 * reply renderer for the narration between steps.
 */
@Composable
fun TranscriptWorkRow(
    row: TranscriptRow.AgentWork,
    modifier: Modifier = Modifier,
    narration: NarrationContent = PlainNarration,
) {
    val work = row.work as? WorkTranscriptItem ?: return
    WorkRow(work.item, work.parentTurn, modifier, work.statusLine, narration, work.stopped, work.waiting, iconsFollow = row.reply?.lastReply == true)
}
