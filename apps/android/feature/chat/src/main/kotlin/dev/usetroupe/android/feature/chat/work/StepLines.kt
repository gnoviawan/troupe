package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus

/*
 * A turn's steps: narration, and between two messages one folded row for the thoughts and tool calls
 * (the desktop's `layoutTurnSteps`), which opens to one-line sentences.
 * Pure: the transcript draws [StepLine]s and never reasons about tool calls itself.
 */

/** Steps a turn shows at first, and how many each "Show earlier" adds (`TurnSteps.tsx:22-23`). */
const val TURN_STEP_WINDOW = 40
const val TURN_STEP_PAGE = 50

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

/**
 * All the thoughts and tool calls between two messages as one row, "Thought 4 times, ran 16 commands"
 * with their `+a −b`, closed until the reader opens it (`WorkRunGroup.tsx`; Rune `work_run`).
 */
data class RunLine(override val key: String, val summary: ToolActivitySummary, val failed: Boolean, val members: List<StepLine>) : StepLine

/** The runs without the counts that the header of their [turn] says already, right over them. */
internal fun List<StepLine>.withoutCountsOf(turn: ToolActivitySummary?): List<StepLine> = map { line ->
    val said = line is RunLine && turn != null && line.summary.added == turn.added && line.summary.removed == turn.removed
    if (said) (line as RunLine).copy(summary = line.summary.copy(added = 0, removed = 0)) else line
}

data class ThoughtLine(override val key: String, val messages: List<WorkMessage>, val durationMs: Long?) : StepLine

data class NarrationLine(override val key: String, val message: WorkMessage) : StepLine

data class SubagentLine(override val key: String, val calls: List<WorkToolCall>) : StepLine

/** A settled failed step: it stays open with the last lines of its output and what to do next. */
data class FailedLine(override val key: String, val line: CallLine, val tail: List<String>, val output: String) : StepLine

/** "Show 3 earlier steps" (`TurnSteps.tsx:191`). */
fun showEarlierLabel(count: Int): String = "Show $count earlier ${if (count == 1) "step" else "steps"}"

private sealed interface Slot {
    class Run(val members: ArrayList<StepLine> = ArrayList()) : Slot
    class Subagents(val key: String, val calls: ArrayList<WorkToolCall> = ArrayList()) : Slot
    class Narration(val line: NarrationLine) : Slot
}

/**
 * The turn's steps in order, the same while it runs and after (Rune `layout`, `rows.rs`): each run of
 * thoughts and tool calls is one [RunLine], so narration between two runs keeps its seat. Thoughts
 * with no call among them stay bare. Subagents launched between two messages share one row at the
 * first one's place. In a turn the user [stopped], a step still running reads "Stopped" (v2 `C6`).
 * [asLive] keeps a failed step of an ended turn the row it was while the turn ran.
 */
fun stepLines(items: List<TimelineItem>, active: Boolean, stopped: Boolean = false, asLive: Boolean = active): List<StepLine> {
    val slots = ArrayList<Slot>()
    var run: Slot.Run? = null
    var subagents: Slot.Subagents? = null
    fun step(line: StepLine) {
        val open = run ?: Slot.Run().also {
            run = it
            slots += it
        }
        open.members += line
    }
    fun ended(call: WorkToolCall) = stopped && !active && call.isRunning
    items.forEachIndexed { index, item ->
        when (item) {
            is TimelineItem.Tool -> when {
                item.tool.isSubagentCall -> {
                    val group = subagents ?: Slot.Subagents(item.key).also {
                        subagents = it
                        slots += it
                        run = null
                    }
                    group.calls += item.tool
                }
                !item.tool.planTool -> {
                    val line = callLine(item.key, item.tool, stopped = ended(item.tool))
                    step(if (!asLive && line.failed) failedLine(line) else line)
                }
                else -> Unit
            }
            is TimelineItem.ThoughtGroup -> {
                val start = item.messages.map { it.timestamp }.filter { it > 0 }.minOrNull()
                val next = items.getOrNull(index + 1)?.let(::startOf)
                val duration = if (start != null && next != null && next > start) next - start else null
                step(ThoughtLine(item.key, item.messages, duration))
            }
            is TimelineItem.Message -> {
                run = null
                subagents = null
                slots += Slot.Narration(NarrationLine(item.key, item.message))
            }
            else -> Unit
        }
    }
    return slots.flatMap { slot ->
        when (slot) {
            is Slot.Narration -> listOf(slot.line)
            is Slot.Subagents -> listOf(SubagentLine(slot.key, slot.calls))
            is Slot.Run -> {
                val calls = slot.members.mapNotNull { (it as? CallLine ?: (it as? FailedLine)?.line)?.call }
                val summary = summarizeToolActivity(calls, thoughts = slot.members.size - calls.size, running = { it.isRunning && !ended(it) })
                if (summary == null || calls.isEmpty()) {
                    slot.members
                } else {
                    listOf(RunLine("run:${slot.members.first().key}", summary, failed = calls.any { it.status == ToolCallStatus.Failed }, slot.members))
                }
            }
        }
    }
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
        diff = summary.diffStat.takeIf { kind == "edit" },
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

/** The last of the steps that failed ([failedSteps]), with the end of its output. */
fun lastFailedStep(items: List<TimelineItem>): FailedLine? =
    items.lastOrNull(::isFailedStep)?.let { failedLine(callLine(it.key, (it as TimelineItem.Tool).tool)) }

/** What a call printed: its terminal output, else its readable result, else its text content. */
fun commandOutput(call: WorkToolCall): String =
    call.terminalOutput?.takeIf { it.isNotBlank() }
        ?: readableOutput(call.rawOutput).takeIf { it.isNotBlank() }
        ?: call.content.mapNotNull { if (it is ToolCallContent.Diff) null else extractItemText(it) ?: it.textBlock()?.let(::withoutFence) }.joinToString("\n")

/** An adapter puts what a tool printed into one code block, so that a reader of markdown shows it as it is. */
private fun withoutFence(text: String): String {
    val lines = text.trim().lines()
    val fence = lines.first().takeWhile { it == '`' }
    val body = lines.drop(1).dropLast(1)
    // Markdown lets a fence stand a little in.
    return if (fence.length >= 3 && lines.size > 1 && lines.last().trimStart() == fence && body.none { it.trimStart().startsWith(fence) }) body.joinToString("\n") else text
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

/** [formatTurnDuration] of a time that is known: `1s`, `48s`, `1m 48s`. */
fun formatStepDuration(ms: Long): String = formatTurnDuration(ms) ?: "0s"

/** The turn's failed steps; a subagent's own end is its row's to tell. */
fun failedSteps(items: List<TimelineItem>): Int = items.count(::isFailedStep)

private fun isFailedStep(item: TimelineItem): Boolean =
    item is TimelineItem.Tool && !item.tool.isSubagentCall && !item.tool.planTool && item.tool.status == ToolCallStatus.Failed

/** "1 step failed" / "2 steps failed". */
fun failedStepsLabel(count: Int): String = "$count ${if (count == 1) "step" else "steps"} failed"

/** [failedStepsLabel] where the row is too narrow for it: "20 failed". */
fun failedShortLabel(count: Int): String = "$count failed"

/** What "Ask <agent> to fix" sends: the step, the end of its output, and the ask. */
fun askToFixText(line: FailedLine): String = buildString {
    append("This step failed: ").append(line.line.sentence.text).append('.')
    if (line.tail.isNotEmpty()) {
        // Longer than any in what the step printed, so that the block ends only here.
        val fence = "`".repeat(maxOf(3, line.tail.maxOf { row -> row.trimStart().takeWhile { it == '`' }.length } + 1))
        append("\n\n$fence\n").append(line.tail.joinToString("\n")).append("\n$fence")
    }
    append("\n\nPlease fix it.")
}

/** The strip's words for a failed step: "bun run lint failed". It never holds a whole script ([failedCommandText]). */
fun failedStripText(line: CallLine): String =
    if (line.call.kind?.value == "execute") failedCommandText(line.sentence.target) else "${line.sentence.target.ifEmpty { line.sentence.text }} failed"
