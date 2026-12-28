package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.chat.work.SubagentRowState
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.formatSubagentElapsed
import dev.usetroupe.android.feature.projects.shell.ChatRowUi
import dev.usetroupe.android.feature.projects.shell.RowStatus

/**
 * A subagent in the Work sheet as Home's chat row (mockup `d-subagents`: "one row component for
 * chats and subagents"): the logo of the agent that runs it, its title, its state and what it does or
 * found, and how long it ran.
 */
object SubagentRows {
    fun row(state: SubagentRowState): ChatRowUi = ChatRowUi(
        id = state.toolCallId,
        title = state.title,
        agentLogo = state.agentLogo,
        status = when (state.status) {
            SubagentStatus.Running -> if (state.waiting) RowStatus.NeedsYou else RowStatus.Working
            SubagentStatus.Failed -> RowStatus.Failed
            SubagentStatus.Done, SubagentStatus.Stopped -> RowStatus.Idle
        },
        note = listOfNotNull(
            when (state.status) {
                SubagentStatus.Done -> "Done"
                SubagentStatus.Stopped -> "Stopped"
                else -> null
            },
            if (state.stopping) "Stopping" else state.detail,
        ).joinToString(", ").ifEmpty { null },
        time = state.elapsedMs?.let(::formatSubagentElapsed),
    )
}
