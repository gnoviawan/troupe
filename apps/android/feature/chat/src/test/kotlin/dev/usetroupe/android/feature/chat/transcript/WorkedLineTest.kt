package dev.usetroupe.android.feature.chat.transcript

import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.feature.chat.work.LineStat
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import org.junit.Assert.assertEquals
import org.junit.Test

class WorkedLineTest {
    private fun edit(id: String, path: String, added: Int, removed: Int, status: ToolCallStatus = ToolCallStatus.Completed) = WorkToolCall(
        toolCallId = id,
        kind = ToolKind("edit"),
        status = status,
        locations = listOf(ToolCallLocation(path)),
        diffStat = LineStat(added, removed),
    )

    private fun read(id: String, path: String) = WorkToolCall(toolCallId = id, kind = ToolKind("read"), status = ToolCallStatus.Completed, locations = listOf(ToolCallLocation(path)))

    @Test
    fun aFinishedTurnReadsItsTimeFilesAndLines() {
        val calls = listOf(
            read("r1", "src/styles/login.css"),
            edit("e1", "src/styles/login.css", 9, 1),
            edit("e2", "src/styles/login.css", 1, 0),
            edit("e3", "src/pages/signup.tsx", 3, 0),
        )
        val summary = workedSummary(72_000, calls)
        assertEquals(WorkedSummary("1m 12s", 2, 13, 1), summary)
        assertEquals("Worked 1m 12s · 2 files +13 −1", workedWords(summary))
    }

    @Test
    fun oneFileReadsSingularAndAFailedEditCountsNothing() {
        val calls = listOf(edit("e1", "a.kt", 6, 6), edit("e2", "b.kt", 40, 2, ToolCallStatus.Failed))
        assertEquals("Worked 38s · 1 file +6 −6", workedWords(workedSummary(38_000, calls)))
    }

    @Test
    fun aTurnThatChangedNothingReadsOnlyItsTime() {
        assertEquals("Worked 22s", workedWords(workedSummary(22_000, listOf(read("r1", "a.kt")))))
        assertEquals("Worked", workedWords(workedSummary(null, emptyList())))
    }
}
