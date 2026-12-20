package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.feature.chat.work.DiffLine
import dev.usetroupe.android.feature.chat.work.FileDiffUiState
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.feature.chat.work.diffLines
import dev.usetroupe.android.feature.chat.work.toolCallPath

/**
 * The full-screen diff of one changed file, from the same calls the Changes list reads
 * ([WorkMapping.changedFiles]): each edit's ACP `diff` content for that path, oldest first. An edit
 * that settled the file but brought no diff text (a restored history summary) counts as missing.
 */
object DiffMapping {
    fun file(calls: List<WorkToolCall>, cwd: String, path: String): FileDiffUiState? {
        val files = WorkMapping.changedFiles(calls, cwd)
        val index = files.indexOfFirst { it.path == path }
        if (index < 0) return null
        val edits = ArrayList<List<DiffLine>>()
        var missing = 0
        for (call in calls) {
            if (call.kind?.value != "edit" || call.status == ToolCallStatus.Failed) continue
            val diffs = call.content.filterIsInstance<ToolCallContent.Diff>()
                .filter { WorkMapping.resolveFilePath(it.path, cwd) == path }
            when {
                diffs.isNotEmpty() -> diffs.forEach { edits += diffLines(it.oldText, it.newText) }
                toolCallPath(call)?.trim()?.let { WorkMapping.resolveFilePath(it, cwd) } == path -> missing++
            }
        }
        return FileDiffUiState(
            file = files[index],
            edits = edits,
            missing = missing,
            position = index + 1,
            total = files.size,
            previous = files.getOrNull(index - 1)?.path,
            next = files.getOrNull(index + 1)?.path,
        )
    }
}
