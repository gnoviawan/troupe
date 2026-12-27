package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.data.push.TurnEnd
import dev.usetroupe.android.core.model.PushKind
import dev.usetroupe.android.core.model.PushPayload
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class NoticeMapperTest {
    private val everything = NotificationChoices(needsYou = true, problems = true, finished = true)

    private fun message(kind: PushKind, body: String, chat: String? = "c1", title: String = "Clean up the build cache", event: String = "e1", host: String = "h1") =
        PushPayload(1, event, host, chat, kind, title, body)

    private fun approval(body: String = "Approval needed: rm -rf build", event: String = "req-1") = message(PushKind.PermissionNeeded, body, event = event)

    private fun map(message: PushPayload, choices: NotificationChoices = everything, end: TurnEnd? = null, many: Boolean = false, unlock: Boolean = true) =
        NoticeMapper.map(message, NoticeContext(choices, "Studio", many, unlock), end)

    @Test
    fun anApprovalShowsTheTitleAndNotTheCommand() {
        assertEquals(
            Notice(ChatPlace("h1", "c1"), NoticeChannel.NeedsYou, "Clean up the build cache", "Needs you. Wants your approval."),
            map(approval()),
        )
    }

    @Test
    fun theCommandShowsOnlyWhenAskedFor() {
        assertEquals("Needs you to allow: rm -rf build", map(approval(), everything.copy(showCommand = true))?.text)
        assertEquals("Needs you. Wants your approval.", map(approval("Approval needed"), everything.copy(showCommand = true))?.text)
    }

    @Test
    fun allowOnceNeedsTheWholeCommandOnShow() {
        val buttons = everything.copy(answerButtons = true)
        assertEquals(listOf(NoticeButton.Reject), map(approval(), buttons)?.buttons)
        val both = map(approval(), buttons.copy(showCommand = true))
        assertEquals(listOf(NoticeButton.AllowOnce, NoticeButton.Reject), both?.buttons)
        assertEquals("req-1", both?.requestId)
        assertEquals(listOf(NoticeButton.Reject), map(approval("Approval needed: rm -rf bui…"), buttons.copy(showCommand = true))?.buttons)
    }

    @Test
    fun aCommandReadFromTheChatIsOneLineAndNeverHalfAllowed() {
        val all = everything.copy(answerButtons = true, showCommand = true)
        fun read(title: String) = NoticeMapper.map(approval("Approval needed"), NoticeContext(all, "Studio"), request = title)
        assertEquals("Needs you to allow: cd app && npm test", read("cd app &&\n\t npm  test\n")?.text)
        assertEquals("Needs you. Wants your approval.", read(" \n ")?.text)

        val whole = read("x".repeat(120))
        assertEquals("Needs you to allow: " + "x".repeat(120), whole?.text)
        assertEquals(listOf(NoticeButton.AllowOnce, NoticeButton.Reject), whole?.buttons)
        val cut = read("x".repeat(121))
        assertEquals("Needs you to allow: " + "x".repeat(119) + "…", cut?.text)
        assertEquals(listOf(NoticeButton.Reject), cut?.buttons)
    }

    @Test
    fun noButtonsWhenAndroidCannotAskForTheUnlockOrTheComputerItselfAsks() {
        val all = everything.copy(answerButtons = true, showCommand = true)
        assertEquals(emptyList<NoticeButton>(), map(approval(), all, unlock = false)?.buttons)
        assertEquals(emptyList<NoticeButton>(), map(approval(event = "host:7"), all)?.buttons)
        assertNull(map(approval(), everything.copy(showCommand = true))?.requestId)
    }

    @Test
    fun aQuestion() {
        val notice = map(message(PushKind.QuestionWaiting, "Question waiting"), everything.copy(answerButtons = true))
        assertEquals("Needs you. Asks a question.", notice?.text)
        assertEquals(NoticeChannel.NeedsYou, notice?.channel)
        assertEquals(emptyList<NoticeButton>(), notice?.buttons)
    }

    @Test
    fun aTurnThatEndedGoesUnderHowItEnded() {
        val ended = message(PushKind.TurnFinished, "Agent finished")
        assertEquals(NoticeChannel.Finished to "Finished.", map(ended, end = TurnEnd.Finished)?.let { it.channel to it.text })
        assertEquals(NoticeChannel.Problems to "Stopped before the end.", map(ended, end = TurnEnd.Failed)?.let { it.channel to it.text })
        assertEquals(NoticeChannel.Problems to "Stopped at the usage limit.", map(ended, end = TurnEnd.AtLimit)?.let { it.channel to it.text })
        assertEquals(NoticeChannel.Finished to "Stopped. Open the chat to see how it ended.", map(ended, end = null)?.let { it.channel to it.text })
    }

    @Test
    fun eachSwitchKeepsItsKindAway() {
        val ended = message(PushKind.TurnFinished, "Agent finished")
        assertNull(map(ended, everything.copy(finished = false), TurnEnd.Finished))
        assertNull(map(ended, everything.copy(problems = false), TurnEnd.Failed))
        assertNull(map(ended, everything.copy(problems = false), TurnEnd.AtLimit))
        assertEquals(NoticeChannel.Problems, map(ended, everything.copy(finished = false), end = null)?.channel)
        val quiet = everything.copy(needsYou = false)
        assertNull(map(approval(), quiet))
        assertNull(map(message(PushKind.QuestionWaiting, "Question waiting"), quiet))
        assertNull(map(message(PushKind.DevicePaired, "New device paired", chat = null), quiet))
        assertNull(map(message(PushKind("new-kind"), "x"), quiet))
    }

    @Test
    fun theDeviceKindsNameTheComputerAndOpenIt() {
        assertEquals(
            Notice(ChatPlace("h1", null), NoticeChannel.NeedsYou, "Studio", "A new device was paired."),
            map(message(PushKind.DevicePaired, "New device paired", chat = null, title = "Troupe")),
        )
        val asks = map(message(PushKind.DeviceChangesRequested, "Pixel wants to make changes", chat = null, title = "Troupe"))
        assertEquals("A device asks to make changes.", asks?.text)
    }

    /** The words of a computer that hides its content (`push/payload.rs`, `hide_content`). */
    @Test
    fun hiddenContentStaysReadable() {
        val hidden = message(PushKind.PermissionNeeded, "An agent needs you", title = "Troupe")
        val notice = map(hidden, everything.copy(showCommand = true, answerButtons = true))
        assertEquals("Troupe" to "Needs you. Wants your approval.", notice?.let { it.title to it.text })
        assertEquals(listOf(NoticeButton.Reject), notice?.buttons)
    }

    @Test
    fun anUnknownKindSaysNothingOfItsText() {
        val notice = map(message(PushKind("budget-reached"), "secret words"), everything.copy(showCommand = true))
        assertEquals("Open Troupe to see what is new.", notice?.text)
        assertFalse("secret" in notice.toString())
    }

    @Test
    fun withTwoComputersEachNoticeSaysWhichOne() {
        assertNull(map(approval())?.computer)
        assertEquals("Studio", map(approval(), many = true)?.computer)
        val other = NoticeMapper.map(approval().copy(hostId = "h2"), NoticeContext(everything, "Laptop", manyComputers = true))
        assertEquals("Laptop" to ChatPlace("h2", "c1"), other?.let { it.computer to it.place })
    }
}
