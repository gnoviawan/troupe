package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ToolCallContent
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull
import kotlin.math.abs
import kotlin.math.floor

/*
 * Tool call one-liners and run summaries, ported from `components/chat/tool-call-summary.ts`.
 * Tool input shapes vary per agent, so extraction is best-effort across common key names.
 */

/** `{ verb, primary, detail, diffStat }` (`ToolCallSummary`, `tool-call-summary.ts:14-27`). */
data class ToolCallSummary(
    val verb: String,
    val primary: String,
    val detail: String?,
    val diffStat: LineStat? = null,
)

/** One run's rolled-up label and summed diff counts (`ToolActivitySummary`). */
data class ToolActivitySummary(val label: String, val added: Int, val removed: Int)

internal fun JsonElement?.asRecord(): JsonObject? = this as? JsonObject

/** The first key holding a non-blank string, trimmed (`firstString`, `:33-43`). */
internal fun JsonObject?.firstString(keys: List<String>): String? {
    if (this == null) return null
    for (key in keys) {
        val value = this[key]
        if (value is JsonPrimitive && value.isString) {
            val trimmed = value.content.trim()
            if (trimmed.isNotEmpty()) return trimmed
        }
    }
    return null
}

private fun JsonObject?.firstNumber(keys: List<String>): Double? {
    if (this == null) return null
    for (key in keys) {
        val value = this[key]
        if (value is JsonPrimitive && !value.isString) {
            val number = value.doubleOrNull
            if (number != null && number.isFinite()) return number
        }
    }
    return null
}

/** A number as JavaScript prints it in a template string: `185`, not `185.0`. */
internal fun jsNumber(value: Double): String =
    if (value == floor(value) && abs(value) < 1e21) value.toLong().toString() else value.toString()

val PATH_KEYS = listOf(
    "path", "filePath", "file_path", "file", "target_file", "targetFile", "abspath", "absPath", "filename", "fileName",
)
private val COMMAND_KEYS = listOf("command", "cmd", "script", "commandLine")
private val QUERY_KEYS = listOf("query", "pattern", "q", "search", "searchTerm", "regex")
private val URL_KEYS = listOf("url", "uri", "href", "link")

/** Keys that commonly carry readable text in a content item or raw output (`READABLE_TEXT_KEYS`). */
val READABLE_TEXT_KEYS = listOf("output", "stdout", "result", "text", "content", "message")

/** Final path segment, `/` or `\` (`baseName`, `:93-97`). */
fun baseName(path: String): String {
    val trimmed = path.trimEnd('/', '\\')
    val idx = maxOf(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'))
    return if (idx >= 0) trimmed.substring(idx + 1) else trimmed
}

private class DiffInfo(val path: String?, val added: Int, val removed: Int, val hasDiff: Boolean)

private fun diffInfo(content: List<ToolCallContent>): DiffInfo {
    var added = 0
    var removed = 0
    var path: String? = null
    var hasDiff = false
    for (item in content) {
        if (item is ToolCallContent.Diff) {
            hasDiff = true
            if (path == null && item.path.isNotEmpty()) path = item.path
            val counts = diffLineCounts(item.oldText, item.newText)
            added += counts.added
            removed += counts.removed
        }
    }
    return DiffInfo(path, added, removed, hasDiff)
}

/**
 * Best-effort file path of a call: `locations`, then `rawInput` by [PATH_KEYS], then the first
 * diff's path (`toolCallPath`, `:166-174`).
 */
fun toolCallPath(call: WorkToolCall): String? {
    call.locations.firstOrNull()?.path?.takeIf { it.isNotEmpty() }?.let { return it }
    call.rawInput.asRecord().firstString(PATH_KEYS)?.let { return it }
    return call.content.firstNotNullOfOrNull { (it as? ToolCallContent.Diff)?.path?.takeIf(String::isNotEmpty) }
}

/** Every path a file-changing call claims, trimmed and deduped in order (`toolCallChangedPaths`). */
fun toolCallChangedPaths(call: WorkToolCall): List<String> {
    val paths = LinkedHashSet<String>()
    val candidates = listOf(toolCallPath(call)) +
        call.locations.map { it.path } +
        call.content.map { (it as? ToolCallContent.Diff)?.path }
    for (raw in candidates) {
        val path = raw?.trim()
        if (!path.isNullOrEmpty()) paths += path
    }
    return paths.toList()
}

/** `L<start>-<end>` from common range keys (`lineRange`, `:201-209`). */
private fun lineRange(input: JsonObject?): String? {
    val start = input.firstNumber(listOf("startLine", "start_line", "start", "line", "lineStart"))
    val end = input.firstNumber(listOf("endLine", "end_line", "end", "lineEnd"))
    if (start != null && end != null) return "L${jsNumber(start)}-${jsNumber(end)}"
    val offset = input.firstNumber(listOf("offset"))
    val limit = input.firstNumber(listOf("limit", "count", "lines"))
    if (offset != null && limit != null && limit > 0) return "L${jsNumber(offset)}-${jsNumber(offset + limit)}"
    return null
}

/**
 * A readable result from raw tool output, skipping the machine envelope: a plain `output` style
 * field, then a unified diff, else "" (`readableOutput`, `:217-231`).
 */
fun readableOutput(value: JsonElement?): String {
    if (value == null) return ""
    if (value is JsonPrimitive) return if (value.isString) value.content.trim() else ""
    val obj = value.asRecord() ?: return ""
    obj.firstString(READABLE_TEXT_KEYS)?.let { return it }
    val meta = obj["metadata"].asRecord()
    meta.firstString(listOf("diff"))?.let { return it }
    val fileDiff = (meta?.get("fileDiff") ?: obj["fileDiff"]).asRecord()
    fileDiff.firstString(listOf("patch", "diff"))?.let { return it }
    return ""
}

private fun runningVerbForKind(kind: String?): String = when (kind) {
    "read" -> "Reading"
    "edit" -> "Editing"
    "delete" -> "Deleting"
    "move" -> "Moving"
    "search" -> "Searching"
    "execute" -> "Running"
    "think" -> "Thinking"
    "fetch" -> "Fetching"
    "switch_mode" -> "Switching mode"
    else -> ""
}

private fun verbForKind(kind: String?): String = when (kind) {
    "read" -> "Read"
    "edit" -> "Edited"
    "delete" -> "Deleted"
    "move" -> "Moved"
    "search" -> "Searched"
    "execute" -> "Ran"
    "think" -> "Thinking"
    "fetch" -> "Fetched"
    "switch_mode" -> "Switched mode"
    else -> ""
}

/**
 * A compact description of a tool call from its kind, input and content, falling back to the
 * agent's own title (`describeToolCall`, `tool-call-summary.ts:337-410`).
 */
fun describeToolCall(call: WorkToolCall): ToolCallSummary {
    val input = call.rawInput.asRecord()
    val title = call.title?.trim()
    val kind = call.kind?.value
    val running = call.isRunning
    val verb = if (running) runningVerbForKind(kind) else verbForKind(kind)

    // A dispatch reads as its task name; the robot icon carries the meaning.
    call.subagent?.let { return ToolCallSummary("", it.title, null) }
    if (call.subagentControl) return ToolCallSummary("", title ?: "Agent command", null)

    return when (kind) {
        "read", "delete", "move" -> {
            val path = toolCallPath(call)
            val primary = if (path != null) baseName(path) else title ?: "file"
            ToolCallSummary(verb, primary, if (kind == "read") lineRange(input) else null)
        }
        "edit" -> {
            val diff = diffInfo(call.content)
            val path = toolCallPath(call)
            val primary = if (path != null) baseName(path) else title ?: "file"
            // Restored calls carry no diff content; the host's durable summary has the counts.
            val stat = if (diff.hasDiff) LineStat(diff.added, diff.removed) else call.diffStat
            val detail = stat?.let { if (it.removed > 0) "+${it.added} −${it.removed}" else "+${it.added}" }
            ToolCallSummary(verb, primary, detail, stat)
        }
        "execute" -> ToolCallSummary(verb, input.firstString(COMMAND_KEYS) ?: title ?: "command", null)
        "search" -> ToolCallSummary(verb, input.firstString(QUERY_KEYS) ?: title ?: "", null)
        "fetch" -> ToolCallSummary(verb, input.firstString(URL_KEYS) ?: title ?: "", null)
        "think" -> ToolCallSummary(verb, input.firstString(listOf("thought", "text", "message")) ?: title ?: "Thinking", null)
        "switch_mode" -> ToolCallSummary(verb, title ?: "switch_mode", null)
        else -> {
            val human = humanToolTitle(call, running)
            if (human != null) {
                ToolCallSummary(human.verb, human.primary, human.detail)
            } else {
                ToolCallSummary(verb, title ?: kind ?: "Tool call", null)
            }
        }
    }
}

internal enum class ActivityCategory(val one: String, val many: (Int) -> String) {
    Command("ran 1 command", { "ran $it commands" }),
    FileRead("read 1 file", { "read $it files" }),
    FileCreated("created 1 file", { "created $it files" }),
    FileEdited("edited 1 file", { "edited $it files" }),
    FileDeleted("deleted 1 file", { "deleted $it files" }),
    FileMoved("moved 1 file", { "moved $it files" }),
    Search("ran 1 search", { "ran $it searches" }),
    Fetch("fetched 1 page", { "fetched $it pages" }),
    Agent("ran 1 agent", { "ran $it agents" }),
    BackgroundAgent("ran 1 background agent", { "ran $it background agents" }),
    AgentControl("sent 1 agent command", { "sent $it agent commands" }),
    Mode("switched mode", { "switched mode $it times" }),
    Other("used 1 tool", { "used $it tools" }),
}

/** Create-only edit: some diff, and every diff created its file (`isFileCreation`, `:432-437`). */
internal fun isFileCreation(call: WorkToolCall): Boolean {
    val diffs = call.content.filterIsInstance<ToolCallContent.Diff>()
    return diffs.isNotEmpty() && diffs.all { it.oldText == null }
}

/** First match wins; subagent checks lead (`ACTIVITY_CATEGORY_RULES`, `:443-459`). */
internal fun activityCategory(call: WorkToolCall): ActivityCategory = when {
    call.subagentControl -> ActivityCategory.AgentControl
    call.subagent?.background == true -> ActivityCategory.BackgroundAgent
    call.subagent != null -> ActivityCategory.Agent
    call.kind?.value == "execute" -> ActivityCategory.Command
    call.kind?.value == "read" -> ActivityCategory.FileRead
    call.kind?.value == "edit" && isFileCreation(call) -> ActivityCategory.FileCreated
    call.kind?.value == "edit" -> ActivityCategory.FileEdited
    call.kind?.value == "delete" -> ActivityCategory.FileDeleted
    call.kind?.value == "move" -> ActivityCategory.FileMoved
    call.kind?.value == "search" -> ActivityCategory.Search
    call.kind?.value == "fetch" -> ActivityCategory.Fetch
    call.kind?.value == "switch_mode" -> ActivityCategory.Mode
    else -> ActivityCategory.Other
}

/** The label is `nowrap`, so the phrase count bounds its length (`MAX_ACTIVITY_PHRASES`). */
private const val MAX_ACTIVITY_PHRASES = 4

private class PhraseCount(val one: String, val many: (Int) -> String, val count: Int)

/**
 * Roll calls into one categorized line, "Ran 2 commands, created 1 file", plus summed diff counts.
 * A thought count leads; phrases keep first-occurrence order; past four the label ends
 * ", and N more" where N counts the hidden calls. Null with neither calls nor thoughts
 * (`summarizeToolActivity`, `tool-call-summary.ts:502-531`).
 */
fun summarizeToolActivity(calls: List<WorkToolCall>, thoughts: Int = 0): ToolActivitySummary? {
    if (calls.isEmpty() && thoughts == 0) return null
    val counts = LinkedHashMap<ActivityCategory, Int>()
    var added = 0
    var removed = 0
    for (call in calls) {
        val category = activityCategory(call)
        counts[category] = (counts[category] ?: 0) + 1
        describeToolCall(call).diffStat?.let {
            added += it.added
            removed += it.removed
        }
    }
    val entries = counts.map { (category, count) -> PhraseCount(category.one, category.many, count) }.toMutableList()
    if (thoughts > 0) entries.add(0, PhraseCount("thought", { "thought $it times" }, thoughts))
    val phrases = entries.take(MAX_ACTIVITY_PHRASES).map { if (it.count == 1) it.one else it.many(it.count) }
    val hiddenCalls = entries.drop(MAX_ACTIVITY_PHRASES).sumOf { it.count }
    var label = phrases.joinToString(", ")
    if (hiddenCalls > 0) label += ", and $hiddenCalls more"
    return ToolActivitySummary(label.replaceFirstChar { it.uppercaseChar() }, added, removed)
}

/**
 * A readable string from an unrecognized content item: common text keys, then one level of
 * nesting; null renders nothing (`extractItemText`, `ToolCallCard.tsx:108-120`).
 */
internal fun extractItemText(item: ToolCallContent): String? {
    val record = (item as? ToolCallContent.Unknown)?.raw ?: return null
    record.firstString(READABLE_TEXT_KEYS)?.let { return it }
    for (key in READABLE_TEXT_KEYS) {
        record[key].asRecord()?.firstString(READABLE_TEXT_KEYS)?.let { return it }
    }
    return null
}

/** The text of a `content` item, when it is a text block. */
internal fun ToolCallContent.textBlock(): String? =
    ((this as? ToolCallContent.Content)?.content as? ContentBlock.Text)?.text
