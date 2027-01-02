package dev.usetroupe.android.feature.chat.work

import java.util.Locale
import kotlin.math.max
import kotlin.math.roundToLong

/*
 * The work rows' wording and number formats, each ported from the web helper it cites.
 */

/**
 * The one form of a time in a chat, of a turn, a step, a subagent or a command: whole seconds, minimum 1, as
 * `{s}s`, `{m}m {s}s`, `{h}h {m}m`; null stays null.
 */
fun formatTurnDuration(durationMs: Long?): String? {
    if (durationMs == null) return null
    val totalSeconds = max(1L, Math.round(durationMs / 1000.0))
    val hours = totalSeconds / 3600
    val minutes = (totalSeconds % 3600) / 60
    val seconds = totalSeconds % 60
    return when {
        hours > 0 -> "${hours}h ${minutes}m"
        minutes > 0 -> "${minutes}m ${seconds}s"
        else -> "${seconds}s"
    }
}

/**
 * The turn header label: an OpenCode status line while active, else "Working…", then
 * "Worked for {duration}" or "Worked" (`TurnActivity.tsx:88-95`).
 */
fun turnActivityLabel(active: Boolean, durationMs: Long?, statusLine: String? = null): String {
    if (active && statusLine != null) return statusLine
    if (active) return "Working…"
    val duration = formatTurnDuration(durationMs)
    return if (duration != null) "Worked for $duration" else "Worked"
}

/** One live line for the active turn; retry wins over compaction (`opencode-status.ts`). */
fun opencodeStatusLine(retryAttempt: Int?, compaction: String?): String? = when {
    retryAttempt != null -> "Retrying, attempt $retryAttempt"
    compaction == "started" -> "Compacting context"
    compaction == "failed" -> "Compaction failed"
    else -> null
}

/** A settled call's elapsed time: `{n}ms`, `{n.n}s`, `{n}s` (`formatDuration`, `ToolCallCard.tsx:182-186`). */
fun formatToolDuration(ms: Long): String = when {
    ms < 1000 -> "${max(0L, ms)}ms"
    ms < 60_000 -> String.format(Locale.ROOT, "%.1fs", ms / 1000.0)
    else -> "${Math.round(ms / 1000.0)}s"
}

/** `842 tok`, `37.8k tok`, `1.2M tok` (`formatTokens`, `subagent-strip.ts:253-260`). */
fun formatTokens(tokens: Double): String {
    val n = max(0L, tokens.roundToLong())
    if (n < 1000) return "$n tok"
    fun compact(value: Double, unit: String) =
        String.format(Locale.ROOT, "%.1f", value).removeSuffix(".0") + "$unit tok"
    return if (n < 1_000_000) compact(n / 1000.0, "k") else compact(n / 1_000_000.0, "M")
}

/** `1 file` / `3 files` (`plural`, `ChatStatusChips.tsx:68-70`, `ChangesPanel.tsx:36-38`). */
fun plural(count: Int, noun: String): String = "$count $noun${if (count == 1) "" else "s"}"

/** Subagent counts by status (`SubagentCounts`); [waiting] of the running ones need an answer. */
data class SubagentCounts(val running: Int = 0, val done: Int = 0, val failed: Int = 0, val stopped: Int = 0, val waiting: Int = 0) {
    val total: Int get() = running + done + failed + stopped

    operator fun get(status: SubagentStatus): Int = when (status) {
        SubagentStatus.Running -> running
        SubagentStatus.Done -> done
        SubagentStatus.Failed -> failed
        SubagentStatus.Stopped -> stopped
    }
}

fun countSubagents(statuses: List<SubagentStatus>, waiting: Int = 0): SubagentCounts = SubagentCounts(
    running = statuses.count { it == SubagentStatus.Running },
    done = statuses.count { it == SubagentStatus.Done },
    failed = statuses.count { it == SubagentStatus.Failed },
    stopped = statuses.count { it == SubagentStatus.Stopped },
    waiting = waiting,
)

/** Count order and words (`COUNT_ORDER`, `COUNT_WORD`, `SubagentRow.tsx:194-201`). */
val SUBAGENT_COUNT_ORDER = listOf(SubagentStatus.Running, SubagentStatus.Done, SubagentStatus.Failed, SubagentStatus.Stopped)

fun subagentCountWord(status: SubagentStatus): String = when (status) {
    SubagentStatus.Running -> "working"
    SubagentStatus.Done -> "done"
    SubagentStatus.Failed -> "failed"
    SubagentStatus.Stopped -> "stopped"
}

/** One count of a group: "2 working", or "1 needs you" for those that wait for an answer. */
internal data class SubagentCount(val words: String, val status: SubagentStatus, val waiting: Boolean = false)

/** The non-zero counts, those that need an answer first and out of the working ones. */
internal fun subagentCountParts(counts: SubagentCounts): List<SubagentCount> {
    val waiting = counts.waiting
    val asks = SubagentCount(if (waiting == 1) "1 needs you" else "$waiting need you", SubagentStatus.Running, waiting = true)
    val others = SUBAGENT_COUNT_ORDER.mapNotNull { status ->
        val count = counts[status] - if (status == SubagentStatus.Running) waiting else 0
        if (count > 0) SubagentCount("$count ${subagentCountWord(status)}", status) else null
    }
    return if (waiting > 0) listOf(asks) + others else others
}

/** "1 working, 2 done": the non-zero counts (`subagentCountSummary`, `SubagentRow.tsx:204-208`). */
fun subagentCountSummary(counts: SubagentCounts): String = subagentCountParts(counts).joinToString(", ") { it.words }

/** The status word (`SUBAGENT_STATUS_WORD`); a running subagent waiting on the user says "Needs input". */
fun subagentStatusWord(status: SubagentStatus, waiting: Boolean = false): String = when {
    waiting -> "Needs input"
    status == SubagentStatus.Running -> "Working"
    status == SubagentStatus.Done -> "Done"
    status == SubagentStatus.Failed -> "Failed"
    else -> "Stopped"
}

/** "Waiting on 1 background subagent" (`ChatStatusChips.tsx:426`); null when none. */
fun subagentWaitingLabel(waiting: Int): String? =
    if (waiting > 0) "Waiting on ${plural(waiting, "background subagent")}" else null

/**
 * The background summary and live hint: "1 running, 2 ended" and
 * "1 command running in the background" (`useBackgroundCommands`, `ChatStatusChips.tsx:349-366`).
 */
fun backgroundSummary(running: Int, ended: Int): String =
    listOfNotNull(
        "$running running".takeIf { running > 0 },
        "$ended ended".takeIf { ended > 0 },
    ).joinToString(", ")

fun backgroundHint(running: Int): String? = when {
    running <= 0 -> null
    running == 1 -> "1 command running in the background"
    else -> "$running commands running in the background"
}

/** Non-blank lines of a thought (`ThoughtGroup.tsx:200`). */
fun thoughtLineCount(text: String): Int = text.split('\n').count { it.isNotBlank() }

/** A thought group's text: each message's text blocks, joined by blank lines (`thoughtTexts`). */
fun thoughtText(messages: List<WorkMessage>): String =
    messages.map { message -> message.blocks.filterIsInstance<MessageBlock.Text>().joinToString("") { it.text } }
        .filter { it.isNotEmpty() }
        .joinToString("\n\n")
