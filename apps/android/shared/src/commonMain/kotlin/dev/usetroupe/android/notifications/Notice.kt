package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.data.push.TurnEnd
import dev.usetroupe.android.core.model.PushKind
import dev.usetroupe.android.core.model.PushPayload
import kotlin.text.unicode.ExperimentalUnicodeApi
import kotlin.text.unicode.codePointCount
import kotlin.text.unicode.offsetByCodePoints

/** The Android channels, so the person can set a sound for each in the phone's settings. */
enum class NoticeChannel(val id: String, val title: String) {
    NeedsYou("needs-you", "Needs you"),
    Problems("problems", "Failed or at a limit"),
    Finished("finished", "Finished"),
}

/** Where a notification leads. A null [chatId] is the computer itself. */
data class ChatPlace(val hostId: String, val chatId: String?)

/**
 * Which notification. Each request or question that waits in a chat has its own, by its id
 * ([waiting]), so what happens to one never touches another. How the last turn of a chat ended has
 * one for the chat, with no [waiting].
 */
data class NoticeKey(val place: ChatPlace, val waiting: String? = null)

/**
 * One notification as the app draws it.
 *
 * It never offers to allow anything. Android gives one set of buttons to every surface, and the
 * banner of a phone in use cuts the text to one line, so a person could allow what they cannot read.
 * To allow, they open the chat, where the whole request stands above the button.
 */
data class Notice(
    val key: NoticeKey,
    val channel: NoticeChannel,
    val title: String,
    val text: String,
    /** The computer's name, when the phone knows more than one. */
    val computer: String? = null,
    /** A Reject button for the request [NoticeKey.waiting]. */
    val canReject: Boolean = false,
)

/** What this phone knows about the computer a message came from. */
data class NoticeContext(
    val choices: NotificationChoices,
    val computerName: String,
    val manyComputers: Boolean = false,
    /** The button is wanted, Android can ask for the unlock before it runs, and the computer lets this phone answer. */
    val canReject: Boolean = false,
)

object NoticeText {
    const val NEEDS_APPROVAL = "Needs you. Wants your approval."
    const val NEEDS_ANSWER = "Needs you. Asks a question."
    const val FINISHED = "Finished."
    const val FAILED = "Stopped before the end."
    const val AT_LIMIT = "Stopped at the usage limit."
    const val ENDED = "Stopped. Open the chat to see how it ended."
    const val DEVICE_PAIRED = "A new device was paired."
    const val DEVICE_ASKS = "A device asks to make changes."
    const val SOMETHING_NEW = "Open Troupe to see what is new."
    const val NOT_SENT = "Your answer did not go through. Open the chat to answer."
    const val NOT_SURE = "It is not sure that your answer arrived. Open the chat to check."

    fun wantsTo(command: String): String = "Needs you to allow: $command"

    /** What a locked phone shows that hides content: neither the chat nor what it wants. */
    fun hidden(notice: Notice): String = when {
        notice.key.place.chatId == null -> SOMETHING_NEW
        notice.channel == NoticeChannel.NeedsYou -> "A chat needs you."
        else -> "A chat stopped."
    }
}

/** Turns a push message into the notification to show, or null when the person did not ask for it. */
object NoticeMapper {
    /** The person wants to read the command, and the message has none: an older Troupe leaves it out. */
    fun lacksCommand(message: PushPayload, choices: NotificationChoices): Boolean =
        message.kind == PushKind.PermissionNeeded && choices.needsYou && choices.showCommand && commandIn(message) == null

    /** [request] is the waiting request's own title, for a message that [lacksCommand]. */
    fun map(message: PushPayload, context: NoticeContext, end: TurnEnd? = null, request: String? = null): Notice? {
        val choices = context.choices
        return when (message.kind) {
            PushKind.PermissionNeeded -> if (choices.needsYou) approval(message, context, request) else null
            PushKind.QuestionWaiting -> if (choices.needsYou) notice(message, context, NoticeChannel.NeedsYou, NoticeText.NEEDS_ANSWER) else null
            PushKind.TurnFinished -> ended(message, context, end)
            PushKind.DevicePaired -> if (choices.needsYou) device(message, context, NoticeText.DEVICE_PAIRED) else null
            PushKind.DeviceChangesRequested -> if (choices.needsYou) device(message, context, NoticeText.DEVICE_ASKS) else null
            // A kind of a newer Troupe: the phone cannot tell how private its text is, so it does not show it.
            else -> if (choices.needsYou) notice(message, context, NoticeChannel.NeedsYou, NoticeText.SOMETHING_NEW) else null
        }
    }

    private fun commandIn(message: PushPayload): String? = message.body.substringAfter(APPROVAL_PREFIX, "").ifBlank { null }

    /** One line of at most [COMMAND_MAX] characters, as the host cuts it (`push/payload.rs`, `sanitize_title`). */
    @OptIn(ExperimentalUnicodeApi::class)
    private fun oneLine(title: String): String? {
        val line = title.map { if (it.isISOControl()) ' ' else it }.joinToString("").trim().replace(SPACES, " ").ifEmpty { return null }
        if (line.codePointCount(0, line.length) <= COMMAND_MAX) return line
        return line.substring(0, line.offsetByCodePoints(0, COMMAND_MAX - 1)) + CUT
    }

    private fun approval(message: PushPayload, context: NoticeContext, request: String?): Notice {
        val command = commandIn(message) ?: request?.let(::oneLine)
        val shown = command?.takeIf { context.choices.showCommand }
        val base = notice(message, context, NoticeChannel.NeedsYou, shown?.let(NoticeText::wantsTo) ?: NoticeText.NEEDS_APPROVAL)
        return base.copy(canReject = context.canReject && message.chatId != null && !message.eventId.startsWith(HOST_TICKET))
    }

    private fun ended(message: PushPayload, context: NoticeContext, end: TurnEnd?): Notice? {
        val choices = context.choices
        return when (end) {
            TurnEnd.Finished -> if (choices.finished) notice(message, context, NoticeChannel.Finished, NoticeText.FINISHED) else null
            TurnEnd.Failed -> if (choices.problems) notice(message, context, NoticeChannel.Problems, NoticeText.FAILED) else null
            TurnEnd.AtLimit -> if (choices.problems) notice(message, context, NoticeChannel.Problems, NoticeText.AT_LIMIT) else null
            // Most turns end well, so an end nobody can explain is no reason to ring for a problem.
            null -> if (choices.finished) notice(message, context, NoticeChannel.Finished, NoticeText.ENDED) else null
        }
    }

    private fun device(message: PushPayload, context: NoticeContext, text: String): Notice = Notice(
        key = NoticeKey(ChatPlace(message.hostId, null), message.eventId),
        channel = NoticeChannel.NeedsYou,
        title = context.computerName,
        text = text,
    )

    private fun notice(message: PushPayload, context: NoticeContext, channel: NoticeChannel, text: String): Notice = Notice(
        key = NoticeKey(ChatPlace(message.hostId, message.chatId), message.eventId.takeIf { channel == NoticeChannel.NeedsYou }),
        channel = channel,
        title = message.title,
        text = text,
        computer = context.computerName.takeIf { context.manyComputers },
    )

    private const val APPROVAL_PREFIX = "Approval needed: "

    /** A browser permission of the computer itself, not an agent's request. */
    private const val HOST_TICKET = "host:"
    private const val CUT = "…"
    private const val COMMAND_MAX = 120
    private val SPACES = Regex("[\\s\\p{Z}]+")
}
