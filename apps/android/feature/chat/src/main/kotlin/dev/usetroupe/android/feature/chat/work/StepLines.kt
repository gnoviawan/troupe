package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus

/*
 * A turn's steps as one-line sentences (mockup `chat-working`, `d-long-turn`, `d-failed-turn`).
 * Pure: the transcript draws [StepLine]s and never reasons about tool calls itself.
 */

/** Steps a turn shows at first, and how many each "Show earlier" adds (`TurnSteps.tsx:22-23`). */
const val TURN_STEP_WINDOW = 40
const val TURN_STEP_PAGE = 50

/** A run of the same kind of settled step this long or longer folds into one row. */
const val FOLD_MIN = 2

/** Output lines a failed step shows before "Show full output". */
const val FAILED_TAIL_LINES = 4

/** A step's sentence: the verb, then its object in medium weight, or in mono for a command. */
data class StepSentence(val verb: String, val target: String, val code: Boolean = false) {
    val text: String get() = listOf(verb, target).filter { it.isNotEmpty() }.joinToString(" ")
}

sealed interface StepLine {
    val key: String
}

/** One tool call. [durationMs] is the settled time; a running call counts up from its start instead. */
data class CallLine(
    override val key: String,
    val call: WorkToolCall,
    val sentence: StepSentence,
    val icon: ToolIconName,
    val durationMs: Long?,
    val diff: LineStat?,
    /** An edit: the file whose full-screen diff the row opens. */
    val diffPath: String?,
    /** The user stopped the turn while this step ran. */
    val stopped: Boolean = false,
) : StepLine {
    val running: Boolean get() = call.isRunning && !stopped
    val failed: Boolean get() = call.status == ToolCallStatus.Failed
}

/** Settled steps of one kind in a row: "Read 44 files", its folders under it, the span they took. */
data class FoldLine(
    override val key: String,
    val icon: ToolIconName,
    val label: String,
    val subtitle: String?,
    val durationMs: Long?,
    val diff: LineStat?,
    val members: List<CallLine>,
) : StepLine {
    /** Edits open to file rows that each open the diff; other folds open to their steps. */
    val files: Boolean get() = members.all { it.diffPath != null }
}

data class ThoughtLine(override val key: String, val messages: List<WorkMessage>, val durationMs: Long?) : StepLine

data class NarrationLine(override val key: String, val message: WorkMessage) : StepLine

data class SubagentLine(override val key: String, val calls: List<WorkToolCall>) : StepLine

/** A settled failed step: it stays open with the last lines of its output and what to do next. */
data class FailedLine(override val key: String, val line: CallLine, val tail: List<String>, val output: String) : StepLine

/** "Show 3 earlier steps" (`TurnSteps.tsx:191`). */
fun showEarlierLabel(count: Int): String = "Show $count earlier ${if (count == 1) "step" else "steps"}"

/**
 * The turn's steps in order. A settled turn folds runs of one kind and opens each failure. In a
 * turn the user [stopped], a step still running reads "Stopped" (v2 `C6`). [asLive] keeps an ended
 * turn's steps the way they read while it ran.
 */
fun stepLines(items: List<TimelineItem>, active: Boolean, stopped: Boolean = false, asLive: Boolean = active): List<StepLine> {
    val lines = ArrayList<StepLine>()
    var subagents: MutableList<WorkToolCall>? = null
    var subagentKey = ""
    fun flushSubagents() {
        subagents?.let { lines += SubagentLine(subagentKey, it.toList()) }
        subagents = null
    }
    items.forEachIndexed { index, item ->
        if (item is TimelineItem.Tool && item.tool.isSubagentCall) {
            val open = subagents ?: mutableListOf<WorkToolCall>().also {
                subagents = it
                subagentKey = item.key
            }
            open += item.tool
            return@forEachIndexed
        }
        flushSubagents()
        when (item) {
            is TimelineItem.Tool -> if (!item.tool.planTool) {
                val line = callLine(item.key, item.tool, stopped = stopped && !active && item.tool.isRunning)
                lines += if (!asLive && line.failed) failedLine(line) else line
            }
            is TimelineItem.ThoughtGroup -> {
                val start = item.messages.map { it.timestamp }.filter { it > 0 }.minOrNull()
                val next = items.getOrNull(index + 1)?.let(::startOf)
                val duration = if (start != null && next != null && next > start) next - start else null
                lines += ThoughtLine(item.key, item.messages, duration)
            }
            is TimelineItem.Message -> lines += NarrationLine(item.key, item.message)
            else -> Unit
        }
    }
    flushSubagents()
    return if (asLive) lines else fold(lines)
}

/** One tool call's line; a [stopped] one reads "Stopped <command>" on a square. */
fun callLine(key: String, call: WorkToolCall, stopped: Boolean = false): CallLine {
    val summary = describeToolCall(call)
    val kind = call.kind?.value
    val creation = kind == "edit" && isFileCreation(call)
    val verb = when {
        stopped -> "Stopped"
        creation && call.isRunning -> "Creating"
        creation -> "Created"
        else -> summary.verb
    }
    val sentence = when (kind) {
        "execute" -> StepSentence(verb, summary.primary, code = true)
        "search" -> StepSentence(verb, if (summary.primary.isEmpty()) "" else "“${summary.primary}”")
        else -> StepSentence(verb, summary.primary)
    }
    val started = call.timestamp
    val ended = call.observedEndedAt
    return CallLine(
        key = key,
        call = call,
        sentence = sentence,
        icon = when {
            stopped -> ToolIconName.Stopped
            creation -> ToolIconName.Create
            else -> toolIconName(call)
        },
        durationMs = if (!call.isRunning && started != null && ended != null && ended >= started) ended - started else null,
        diff = summary.diffStat,
        diffPath = if (kind == "edit" && call.status != ToolCallStatus.Failed) toolCallPath(call)?.trim()?.ifEmpty { null } else null,
        stopped = stopped,
    )
}

private fun startOf(item: TimelineItem): Long? = when (item) {
    is TimelineItem.Tool -> item.tool.timestamp
    is TimelineItem.ThoughtGroup -> item.messages.map { it.timestamp }.filter { it > 0 }.minOrNull()
    is TimelineItem.Message -> item.message.timestamp.takeIf { it > 0 }
    else -> null
}?.takeIf { it > 0 }

private fun failedLine(line: CallLine): FailedLine {
    val output = commandOutput(line.call)
    val tail = output.lineSequence().map { it.trimEnd() }.filter { it.isNotBlank() }.toList().takeLast(FAILED_TAIL_LINES)
    return FailedLine(line.key, line, tail, output)
}

/** What a call printed: its terminal output, else its readable result, else its text content. */
fun commandOutput(call: WorkToolCall): String =
    call.terminalOutput?.takeIf { it.isNotBlank() }
        ?: readableOutput(call.rawOutput).takeIf { it.isNotBlank() }
        ?: call.content.mapNotNull { if (it is ToolCallContent.Diff) null else extractItemText(it) }.joinToString("\n")

/** Folds each run of [FOLD_MIN] or more settled, successful calls of one category. */
private fun fold(lines: List<StepLine>): List<StepLine> {
    val out = ArrayList<StepLine>()
    var run = ArrayList<CallLine>()
    fun flush() {
        if (run.size >= FOLD_MIN) out += foldLine(run) else out += run
        run = ArrayList()
    }
    for (line in lines) {
        val foldable = line is CallLine && !line.running && !line.failed && !line.stopped
        if (foldable && run.isNotEmpty() && activityCategory(run.first().call) != activityCategory((line as CallLine).call)) flush()
        if (foldable) {
            run += line as CallLine
        } else {
            flush()
            out += line
        }
    }
    flush()
    return out
}

private fun foldLine(members: List<CallLine>): FoldLine {
    val category = activityCategory(members.first().call)
    val calls = members.map { it.call }
    val starts = calls.map { it.timestamp }
    val ends = calls.map { it.observedEndedAt }
    val span = if (starts.all { it != null } && ends.all { it != null }) {
        ends.maxOf { it!! } - starts.minOf { it!! }
    } else {
        null
    }
    val added = members.sumOf { it.diff?.added ?: 0 }
    val removed = members.sumOf { it.diff?.removed ?: 0 }
    return FoldLine(
        key = members.first().key,
        icon = members.first().icon,
        label = category.many(members.size).replaceFirstChar { it.uppercaseChar() },
        subtitle = foldSubtitle(category, members),
        durationMs = span?.takeIf { it >= 0 },
        diff = if (added > 0 || removed > 0) LineStat(added, removed) else null,
        members = members,
    )
}

/** Reads name their folders, commands and searches their own words; edits list files when opened. */
private fun foldSubtitle(category: ActivityCategory, members: List<CallLine>): String? = when (category) {
    ActivityCategory.FileRead -> {
        val folders = members.mapNotNull { line -> toolCallPath(line.call)?.let(::parentFolder) }.distinct()
        when {
            folders.isEmpty() -> null
            folders.size <= 3 -> folders.joinToString(", ")
            else -> folders.take(2).joinToString(", ") + ", ${folders.size - 2} more folders"
        }
    }
    ActivityCategory.Command, ActivityCategory.Search -> members.joinToString(", ") { it.sentence.target }.ifBlank { null }
    else -> null
}

/** The last two folders above a file: `src/settings` for `/repo/src/settings/page.tsx`. */
internal fun parentFolder(path: String): String? {
    val parts = path.replace('\\', '/').trimEnd('/').split('/').filter { it.isNotEmpty() }.dropLast(1)
    return parts.takeLast(2).joinToString("/").ifEmpty { null }
}

/** The turn header's words: "Working for 1m 12s" while it runs, else "Worked for 4m 10s". */
fun turnHeaderLabel(active: Boolean, startedAt: Long?, durationMs: Long?, nowMs: Long, statusLine: String? = null): String {
    if (active && statusLine != null) return statusLine
    if (active) {
        val elapsed = if (startedAt != null && nowMs > startedAt) formatTurnDuration(nowMs - startedAt) else null
        return if (elapsed != null) "Working for $elapsed" else "Working…"
    }
    val duration = formatTurnDuration(durationMs)
    return if (duration != null) "Worked for $duration" else "Worked"
}

/** A step's time on the right: `1s`, `48s`, `1m 48s`. */
fun formatStepDuration(ms: Long): String = formatTurnDuration(ms) ?: "0s"

/** The turn's failed steps; a subagent's own end is its row's to tell. */
fun failedSteps(items: List<TimelineItem>): Int = items.count { item ->
    item is TimelineItem.Tool && !item.tool.isSubagentCall && !item.tool.planTool && item.tool.status == ToolCallStatus.Failed
}

/** "1 step failed" / "2 steps failed". */
fun failedStepsLabel(count: Int): String = "$count ${if (count == 1) "step" else "steps"} failed"

/** [failedStepsLabel] where the row is too narrow for it: "20 failed". */
fun failedShortLabel(count: Int): String = "$count failed"

/** What "Ask <agent> to fix" sends: the step, the end of its output, and the ask. */
fun askToFixText(line: FailedLine): String = buildString {
    append("This step failed: ").append(line.line.sentence.text).append('.')
    if (line.tail.isNotEmpty()) {
        append("\n\n```\n").append(line.tail.joinToString("\n")).append("\n```")
    }
    append("\n\nPlease fix it.")
}

/** The strip's words for a failed step: "bun run lint failed". */
fun failedStripText(line: CallLine): String = "${line.sentence.target.ifEmpty { line.sentence.text }} failed"
