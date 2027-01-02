package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import dev.usetroupe.android.feature.chat.transcript.WorkedSummary
import dev.usetroupe.android.feature.chat.transcript.workedSummary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** `components/chat/tool-call-summary.ts` and `tool-call-names.ts`. */
class ToolSummaryTest {
    private fun call(
        kind: ToolKind?,
        title: String? = null,
        status: ToolCallStatus = ToolCallStatus.Completed,
        input: Map<String, Any> = emptyMap(),
        content: List<ToolCallContent> = emptyList(),
    ) = WorkToolCall(
        toolCallId = "id",
        title = title,
        kind = kind,
        status = status,
        content = content,
        rawInput = buildJsonObject {
            input.forEach { (key, value) ->
                when (value) {
                    is String -> put(key, value)
                    is Number -> put(key, value)
                    else -> Unit
                }
            }
        },
    )

    private fun ToolCallSummary.line() = listOfNotNull(verb.ifEmpty { null }, primary, detail).joinToString(" | ")

    @Test
    fun readNamesTheFileAndItsRange() {
        val done = call(ToolKind.Read, input = mapOf("file_path" to "/repo/src/App.tsx", "offset" to 10, "limit" to 20))
        assertEquals("Read | App.tsx | L10-30", describeToolCall(done).line())
        val running = done.copy(status = ToolCallStatus.InProgress)
        assertEquals("Reading | App.tsx | L10-30", describeToolCall(running).line())
        val ranged = call(ToolKind.Read, input = mapOf("path" to "a.kt", "startLine" to 185, "endLine" to 219))
        assertEquals("L185-219", describeToolCall(ranged).detail)
        val located = call(ToolKind.Read, title = "Read file").copy(locations = listOf(ToolCallLocation("C:\\src\\Main.kt")))
        assertEquals("Main.kt", describeToolCall(located).primary)
        assertEquals("Read file", describeToolCall(call(ToolKind.Read, title = "Read file")).primary)
    }

    @Test
    fun editCountsItsDiff() {
        val edit = call(
            ToolKind.Edit,
            content = listOf(ToolCallContent.Diff(path = "/a/b.kt", oldText = "x\ny\n", newText = "x\nz\nw\n")),
        )
        val summary = describeToolCall(edit)
        assertEquals("Edited | b.kt | +2 \u22121", summary.line())
        assertEquals(LineStat(2, 1), summary.diffStat)
        val restored = call(ToolKind.Edit, title = "Edit").copy(diffStat = LineStat(4, 0))
        assertEquals("+4", describeToolCall(restored).detail)
        assertNull(describeToolCall(call(ToolKind.Edit, title = "Edit")).detail)
    }

    @Test
    fun theLinesOfADeletedOrMovedFileCountInItsTurn() {
        fun changed(kind: ToolKind, before: String?, after: String) =
            call(kind, input = mapOf("path" to "src/old.css"), content = listOf(ToolCallContent.Diff(path = "src/old.css", oldText = before, newText = after)))
        val deleted = changed(ToolKind.Delete, "a\nb\n", "")
        val moved = changed(ToolKind.Move, "a\nb\n", "a\nc\n")
        val edited = changed(ToolKind.Edit, "a\n", "b\n")
        assertEquals(LineStat(0, 2), describeToolCall(deleted).diffStat)
        assertEquals(LineStat(1, 1), describeToolCall(moved).diffStat)
        assertEquals("a chat that was loaded again", LineStat(0, 38), describeToolCall(call(ToolKind.Delete).copy(diffStat = LineStat(0, 38))).diffStat)
        val summary = summarizeToolActivity(listOf(edited, deleted, moved))!!
        assertEquals(2 to 4, summary.added to summary.removed)
        assertEquals(WorkedSummary("1m 5s", files = 1, added = 2, removed = 4), workedSummary(65_000, listOf(edited, deleted, moved)))

        assertEquals("its own line as before", "Deleted | old.css", describeToolCall(deleted).line())
        assertNull(callLine("d", deleted).diff)
        assertEquals(LineStat(1, 1), callLine("e", edited).diff)
    }

    @Test
    fun commandsSearchesAndFetchesUseTheirInput() {
        assertEquals("Ran | bun test", describeToolCall(call(ToolKind.Execute, input = mapOf("command" to "bun test"))).line())
        assertEquals("Running | ls", describeToolCall(call(ToolKind.Execute, title = "ls", status = ToolCallStatus.Pending)).line())
        assertEquals("Searched | TODO", describeToolCall(call(ToolKind.Search, input = mapOf("pattern" to "TODO"))).line())
        assertEquals("Fetched | https://x.dev", describeToolCall(call(ToolKind.Fetch, input = mapOf("url" to "https://x.dev"))).line())
        assertEquals("Thinking | Thinking", describeToolCall(call(ToolKind.Think)).line())
        assertEquals("Switched mode | Plan", describeToolCall(call(ToolKind.SwitchMode, title = "Plan")).line())
    }

    @Test
    fun subagentCallsReadAsTheirTask() {
        val dispatch = call(ToolKind.Think, title = "Task").copy(subagent = SubagentInfo("Review the store"))
        assertEquals("Review the store", describeToolCall(dispatch).line())
        val control = call(ToolKind.Other).copy(subagentControl = true)
        assertEquals("Agent command", describeToolCall(control).line())
        assertEquals(ToolIconName.Agent, toolIconName(dispatch))
    }

    @Test
    fun namedToolsReadAsWords() {
        val issue = call(null, title = "mcp__github__create_issue")
        assertEquals("Create issue | github", describeToolCall(issue).line())
        assertEquals(ToolIconName.Mcp, toolIconName(issue))
        val ask = call(ToolKind.Other, title = "mcp__troupe__ask_user", input = mapOf("question" to "Which branch?"))
        assertEquals("Asked | Which branch?", describeToolCall(ask).line())
        assertEquals(ToolIconName.Question, toolIconName(ask))
        val asking = call(ToolKind.Other, title = "mcp__troupe__ask_user", status = ToolCallStatus.InProgress)
        assertEquals("Asking", describeToolCall(asking).line())
        val search = call(ToolKind.Other, title = "ToolSearch", input = mapOf("query" to "select:Read, Edit,"))
        assertEquals("Loaded tools | Read, Edit", describeToolCall(search).line())
        val troupeOther = call(ToolKind.Other, title = "troupe.open_file")
        assertEquals("Open file", describeToolCall(troupeOther).line())
        val gemini = call(ToolKind.Other, title = "list_repos (github MCP Server)")
        assertEquals("List repos | github", describeToolCall(gemini).line())
        // A one-word `server: word` may be prose.
        assertEquals("Note: done", describeToolCall(call(ToolKind.Other, title = "Note: done")).line())
        assertEquals("Tool call", describeToolCall(call(null)).line())
        assertEquals("other", describeToolCall(call(ToolKind.Other)).line())
        val meta = call(ToolKind.Other, title = "Run").copy(
            meta = buildJsonObject { put("claudeCode", buildJsonObject { put("toolName", JsonPrimitive("Skill")) }) },
            rawInput = buildJsonObject { put("skill", "pdf") },
        )
        assertEquals("Used skill | pdf", describeToolCall(meta).line())
        assertEquals("start_chat", troupeToolName(call(null, title = "mcp__troupe__start_chat")))
    }

    @Test
    fun runSummariesCapAtFourPhrases() {
        val calls = listOf(
            call(ToolKind.Execute),
            call(ToolKind.Read),
            call(ToolKind.Edit, content = listOf(ToolCallContent.Diff(path = "n.kt", oldText = null, newText = "a\nb"))),
            call(ToolKind.Delete),
            call(ToolKind.Search),
            call(ToolKind.Fetch),
        )
        val summary = summarizeToolActivity(calls, thoughts = 1)!!
        assertEquals("Thought, ran 1 command, read 1 file, created 1 file, and 3 more", summary.label)
        assertEquals(2, summary.added)
        assertEquals(0, summary.removed)
        assertNull(summarizeToolActivity(emptyList()))
        assertEquals("Thought 3 times", summarizeToolActivity(emptyList(), thoughts = 3)!!.label)
    }

    @Test
    fun runSummariesKeepFirstOccurrenceOrder() {
        val calls = listOf(
            call(ToolKind.Edit, content = listOf(ToolCallContent.Diff(path = "a", oldText = "1\n", newText = "2\n"))),
            call(ToolKind.Execute),
            call(ToolKind.Edit, content = listOf(ToolCallContent.Diff(path = "b", oldText = "1\n", newText = "1\n2\n"))),
            call(ToolKind.SwitchMode),
            call(ToolKind.SwitchMode),
            call(ToolKind.Other).copy(subagent = SubagentInfo("bg", background = true)),
        )
        val summary = summarizeToolActivity(calls)!!
        assertEquals("Edited 2 files, ran 1 command, switched mode 2 times, ran 1 background agent", summary.label)
        assertEquals(2, summary.added)
        assertEquals(1, summary.removed)
    }

    @Test
    fun theShortWordsHaveOneSumForTheFilesThatChanged() {
        fun edit(path: String, created: Boolean = false) =
            call(ToolKind.Edit, content = listOf(ToolCallContent.Diff(path = path, oldText = if (created) null else "1\n", newText = "2\n")))
        val changes = listOf(edit("a"), edit("b"), edit("c"), edit("d", created = true), edit("e", created = true), call(ToolKind.Delete, input = mapOf("path" to "f")))
        val summary = summarizeToolActivity(changes)!!
        assertEquals("Edited 3 files, created 2 files, deleted 1 file", summary.label)
        assertEquals(listOf("Edited 6 files"), summary.shorter)
        assertEquals("a file made and then changed is one", listOf("Edited 6 files"), summarizeToolActivity(changes + edit("d"))!!.shorter)
        assertEquals(listOf("Edited 6 files, ran 1 command", "Edited 6 files"), summarizeToolActivity(changes + call(ToolKind.Execute))!!.shorter)
        val oneKind = summarizeToolActivity(listOf(edit("a"), edit("b"), call(ToolKind.Execute)))!!
        assertEquals("Edited 2 files, ran 1 command", oneKind.label)
        assertEquals(listOf("Edited 2 files"), oneKind.shorter)
        assertEquals("nothing changed", emptyList<String>(), summarizeToolActivity(List(3) { call(ToolKind.Execute) })!!.shorter)
    }

    @Test
    fun oneFileAloneHasItsName() {
        val edit = call(ToolKind.Edit, content = listOf(ToolCallContent.Diff(path = "tests/e2e/login.spec.ts", oldText = "1\n", newText = "2\n")))
        val made = call(ToolKind.Edit, content = listOf(ToolCallContent.Diff(path = "src/new.ts", oldText = null, newText = "2\n")))
        val read = call(ToolKind.Read, input = mapOf("path" to "src/App.tsx"))
        val summary = summarizeToolActivity(listOf(edit))!!
        assertEquals("Edited login.spec.ts", summary.label)
        assertEquals("where the name does not fit", listOf("Edited 1 file"), summary.shorter)
        assertEquals(1 to 1, summary.added to summary.removed)
        assertEquals("Editing login.spec.ts", summarizeToolActivity(listOf(edit), running = { true })!!.label)
        assertEquals("Created new.ts", summarizeToolActivity(listOf(made))!!.label)
        assertEquals(listOf("Created 1 file", "Edited 1 file"), summarizeToolActivity(listOf(made))!!.shorter)
        assertEquals("Read App.tsx", summarizeToolActivity(listOf(read))!!.label)
        assertEquals(listOf("Read 1 file"), summarizeToolActivity(listOf(read))!!.shorter)

        assertEquals("Read 1 file, edited 1 file", summarizeToolActivity(listOf(read, edit))!!.label)
        assertEquals("Thought, edited 1 file", summarizeToolActivity(listOf(edit), thoughts = 1)!!.label)
        assertEquals("no name to say", "Read 1 file", summarizeToolActivity(listOf(call(ToolKind.Read, title = "Read file")))!!.label)
        assertEquals("Ran 1 command", summarizeToolActivity(listOf(call(ToolKind.Execute)))!!.label)
    }

    @Test
    fun callsThatStillRunCountApart() {
        val calls = listOf(call(ToolKind.Execute), call(ToolKind.Read), call(ToolKind.Execute), call(ToolKind.Execute), call(ToolKind.SwitchMode))
        val running = setOf(calls[3], calls[4])
        assertEquals(
            "Thought 2 times, ran 2 commands, read 1 file, running 1 command, and 1 more",
            summarizeToolActivity(calls, thoughts = 2, running = { call -> running.any { it === call } })!!.label,
        )
        assertEquals("Switched mode", summarizeToolActivity(calls.takeLast(1))!!.label)
    }

    @Test
    fun pathsAndOutputs() {
        assertEquals("App.tsx", baseName("/repo/src/App.tsx/"))
        assertEquals("x", baseName("x"))
        val move = call(ToolKind.Move, input = mapOf("path" to " /a/old.kt ")).copy(
            locations = listOf(ToolCallLocation("/a/old.kt"), ToolCallLocation("/a/new.kt")),
        )
        assertEquals(listOf("/a/old.kt", "/a/new.kt"), toolCallChangedPaths(move))
        assertEquals("done", readableOutput(buildJsonObject { put("stdout", " done ") }))
        assertEquals(
            "@@ patch",
            readableOutput(buildJsonObject { put("metadata", buildJsonObject { put("fileDiff", buildJsonObject { put("patch", "@@ patch") }) }) }),
        )
        assertEquals("", readableOutput(buildJsonObject { put("id", 4) }))
        assertEquals("plain", readableOutput(JsonPrimitive("plain")))
    }
}
