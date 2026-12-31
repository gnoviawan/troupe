package dev.usetroupe.android.ui

import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardReply
import dev.usetroupe.android.core.data.workspace.CardToolAnswer
import dev.usetroupe.android.core.data.workspace.CardToolCodes
import dev.usetroupe.android.core.data.workspace.CardToolsApi
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.feature.chat.transcript.cards.CardTools
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject

/**
 * The tools of a card's project over the shown host. The host decides whether a call may change
 * something; this only says what came back, in words for the reader.
 *
 * A call the reader allowed goes out once, and not at all while the computer is out of reach: when
 * its answer is lost the card says that it may have run. A call without their word changes nothing
 * on the host, so one that lost its answer is asked once more.
 */
class HostCardTools(private val chat: (String) -> Target?, private val connected: () -> Boolean) : CardTools {
    /** Where a chat's calls go: its own id on the host, and its project's, null for a chat without one. */
    class Target(val api: CardToolsApi, val chatId: String, val projectId: String?)

    override suspend fun call(chat: String, call: CardCall, approved: Boolean): CardReply {
        val target = this.chat(chat) ?: return CardReply.Failed("This chat is not on the computer you are connected to.")
        val project = target.projectId ?: return CardReply.Failed("This chat has no project, so its cards have no tools.")
        val arguments = call.args as? JsonObject ?: return CardReply.Failed(INVALID)
        if (approved && !connected()) return CardReply.Failed("The computer is out of reach, so nothing was sent.")
        suspend fun ask() = target.api.call(project, target.chatId, call.tool, arguments, approved)
        val answer = withTimeoutOrNull(BUDGET_MS) {
            val first = ask()
            if (first == CardToolAnswer.Lost && !approved) ask() else first
        } ?: CardToolAnswer.Lost
        return when (answer) {
            is CardToolAnswer.Done -> CardReply.Done(answer.result)
            is CardToolAnswer.Refused -> refused(answer, approved)
            CardToolAnswer.Lost -> CardReply.Failed(if (approved) MAYBE else "No answer came back.")
        }
    }

    private fun refused(answer: CardToolAnswer.Refused, approved: Boolean): CardReply = when (answer.code) {
        CardToolCodes.NEEDS_APPROVAL -> CardReply.Asks
        // It ran, and only what it said cannot be shown.
        CardToolCodes.RESULT_TOO_LARGE if approved -> CardReply.Done(JsonNull)
        CardToolCodes.TIMEOUT if approved -> CardReply.Failed(MAYBE)
        CardToolCodes.SERVER_UNAVAILABLE if approved -> CardReply.Failed(MAYBE)
        else -> CardReply.Failed(WORDS[answer.code] ?: answer.message)
    }

    private companion object {
        /** The host gives a tool 60 s and then says so itself. */
        const val BUDGET_MS = 70_000L
        const val MAYBE = "No answer came back, so it may have run. Check before you try again."
        const val INVALID = "The computer cannot read this call."

        /** A code that is not here speaks for itself: a tool's own error, or a newer host's. */
        val WORDS = mapOf(
            CardToolCodes.ROUTE_MISSING to "This computer cannot run tools for cards yet.",
            CardToolCodes.APPROVE_NOT_ALLOWED to "This phone may not allow tools on this computer. Allow it on the computer.",
            WorkspaceCodes.READ_ONLY to "This phone can only view this computer.",
            WorkspaceCodes.FORBIDDEN to "This computer does not run tools for this phone.",
            CardToolCodes.CALL_INVALID to INVALID,
            CardToolCodes.UNAVAILABLE to "Tools are not available on this computer now.",
            CardToolCodes.SERVER_UNKNOWN to "This chat has no server for this tool.",
            CardToolCodes.SERVER_UNAVAILABLE to "The tool's server did not answer.",
            CardToolCodes.AUTH_REQUIRED to "The tool's server needs a sign-in. Sign in from Troupe on the computer.",
            CardToolCodes.TOOL_UNKNOWN to "The server has no such tool.",
            CardToolCodes.TIMEOUT to "The tool took longer than a minute.",
            CardToolCodes.INPUT_REQUIRED to "The tool asked for more input, which a card cannot give.",
            CardToolCodes.TASK to "The tool started a longer task, which a card cannot follow.",
            CardToolCodes.RESULT_TOO_LARGE to "The answer is too large for a card.",
        )
    }
}
