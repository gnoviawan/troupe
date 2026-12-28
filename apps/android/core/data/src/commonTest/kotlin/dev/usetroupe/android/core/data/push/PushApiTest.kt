package dev.usetroupe.android.core.data.push

import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ChatActivityRecord
import dev.usetroupe.android.core.model.ChatActivityState
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.LastTurnError
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.PushConfigReply
import dev.usetroupe.android.core.model.PushKeys
import dev.usetroupe.android.core.model.PushKind
import dev.usetroupe.android.core.model.PushMethods
import dev.usetroupe.android.core.model.PushSubscribePayload
import dev.usetroupe.android.core.model.PushSubscribeReply
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.SessionSnapshot
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.ToolCallUpdate
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionUpdate
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class PushApiTest {
    private val link = FakeHostLink()
    private val api = PushApi(link)
    private val chat = SessionId("chat-1")
    private val subscription = PushSubscription("https://push.example/1", PushKeys("p", "a"))

    private val request = SessionEvent.PermissionRequested(
        agentId = AgentId("agent-1"),
        sessionId = chat,
        requestId = "req-1",
        toolCall = ToolCallUpdate("tool-1"),
        options = listOf(
            PermissionOption("always", "Always", PermissionOptionKind.AllowAlways),
            PermissionOption("once", "Allow", PermissionOptionKind.AllowOnce),
            PermissionOption("no", "Reject", PermissionOptionKind.RejectOnce),
        ),
    )

    private fun page(error: LastTurnError?) =
        MaterializedSessionPayload(SessionPayloadMetadata(chat, messageCount = 1, lastSeq = 1, lastTurnError = error), messages = emptyList())

    @Test
    fun aComputerThatCannotSendIsTooOldAndOneThatIsSilentIsNot() = runTest {
        link.respond(PushMethods.Config.type, PushConfigReply("key", supported = true))
        assertEquals(PushReply.Ok("key"), api.publicKey())
        link.respond(PushMethods.Config.type, PushConfigReply("key", supported = false))
        assertEquals(PushReply.TooOld, api.publicKey())
        link.refuse(PushMethods.Config.type, "not_implemented")
        assertEquals(PushReply.TooOld, api.publicKey())
        link.refuse(PushMethods.Config.type, "unsupported")
        assertEquals(PushReply.Refused("unsupported"), api.publicKey(), "it knows the request and cannot do it")
        link.failWith(PushMethods.Config.type, RequestFailure.Timeout)
        assertEquals(PushReply.NoAnswer, api.publicKey())
    }

    @Test
    fun subscribeSendsTheEndpointAndNamesARefusal() = runTest {
        link.respond(PushMethods.Subscribe.type, PushSubscribeReply("sub-1"))
        assertEquals(PushReply.Ok("sub-1"), api.subscribe(subscription, listOf(PushKind.TurnFailed)))
        assertEquals(
            PushSubscribePayload(subscription, origin = "https://app.usetroupe.dev", hideContent = false, kinds = listOf(PushKind("turn-failed"))),
            link.callsOf(PushMethods.Subscribe.type).single().payload,
        )
        link.refuse(PushMethods.Subscribe.type, "PUSH_LIMIT")
        assertEquals(PushReply.Refused("PUSH_LIMIT"), api.subscribe(subscription, emptyList()))
    }

    @Test
    fun theEndOfATurnComesFromTheChat() = runTest {
        val tail = WsMethods.GetSessionPayloadTail.type
        link.respond(tail, page(null))
        assertEquals(TurnEnd.Finished, link.turnEnd(chat))
        link.respond(tail, page(LastTurnError(StopReason.Error, "broke")))
        assertEquals(TurnEnd.Failed, link.turnEnd(chat))
        link.respond(tail, page(LastTurnError(StopReason.Error, "limit", providerCode = "provider_session_limit")))
        assertEquals(TurnEnd.AtLimit, link.turnEnd(chat))
        link.failWith(tail, RequestFailure.Timeout)
        assertEquals(null, link.turnEnd(chat))

        link.respond(tail, page(null))
        val next = async { link.turnEnd(chat) }
        delay(1)
        link.watchFlow(WsWatchName.ChatActivity)
            .emit(WatchUpdate.ChatActivity(ChatActivityState(mapOf("chat-1" to ChatActivityRecord(busy = true, needsYou = false, unread = false)))))
        assertEquals(null, next.await(), "the next turn runs, and hides how this one ended")
    }

    @Test
    fun theWordsOfARequestComeFromTheChat() = runTest(UnconfinedTestDispatcher()) {
        val named = request.copy(toolCall = ToolCallUpdate("tool-1", title = "npm test -- auth"))
        val title = async { link.requestTitle(chat, "req-1") }
        link.stream("chat-1").push(SessionUpdate.CaughtUp(listOf(request.copy(requestId = "req-0"), named)))
        assertEquals("npm test -- auth", title.await())
        assertTrue(link.stream("chat-1").closed)
    }

    @Test
    fun aRejectPicksTheOneTimeOptionAndNamesWhatElseWaits() = runTest(UnconfinedTestDispatcher()) {
        val other = request.copy(requestId = "req-2")
        link.respond(WsMethods.RespondPermission.type, Empty)
        val answer = async { link.rejectRequest(chat, "req-1", CommandId("cmd-1")) }
        link.stream("chat-1").push(SessionUpdate.CaughtUp(listOf(request, other)))
        delay(1)
        link.stream("chat-1").push(SessionUpdate.CaughtUp(listOf(other)))

        assertEquals(RejectOutcome.Settled(listOf(other)), answer.await())
        val sent = link.callsOf(WsMethods.RespondPermission.type).single()
        assertEquals(RespondPermissionPayload(AgentId("agent-1"), "req-1", "no"), sent.payload)
        assertEquals("cmd-1", sent.commandId)
        assertTrue(link.stream("chat-1").closed)
    }

    @Test
    fun whatWasAnsweredMeanwhileDoesNotWait() = runTest(UnconfinedTestDispatcher()) {
        link.respond(WsMethods.RespondPermission.type, Empty)
        val answer = async { link.rejectRequest(chat, "req-1", CommandId("cmd-1")) }
        link.stream("chat-1").push(SessionUpdate.CaughtUp(listOf(request, request.copy(requestId = "req-2"))))
        delay(1)
        link.stream("chat-1").push(SessionUpdate.CaughtUp(emptyList()))
        assertEquals(RejectOutcome.Settled(emptyList()), answer.await())
    }

    /** The person opens the chat while the phone reads what waits in it. */
    @Test
    fun aChatThatOpensMeanwhileEndsTheReadAndNothingElse() = runTest(UnconfinedTestDispatcher()) {
        val title = async { link.requestTitle(chat, "req-1") }
        link.stream("chat-1").end()
        assertEquals(null, title.await())
        val answer = async { link.rejectRequest(chat, "req-1", CommandId("cmd-1")) }
        delay(1)
        link.stream("chat-1").end()
        assertEquals(RejectOutcome.NotSent, answer.await())
    }

    @Test
    fun aRecoveredChatSaysWhatWaitsToo() = runTest(UnconfinedTestDispatcher()) {
        val title = async { link.requestTitle(chat, "req-1") }
        link.stream("chat-1").pending.value = listOf(request.copy(toolCall = ToolCallUpdate("tool-1", title = "npm test")))
        link.stream("chat-1").push(SessionUpdate.Reset(SessionSnapshot(chat, watermark = 1, headSeq = 1, logEpoch = "e", events = emptyList()), emptyList()))
        assertEquals("npm test", title.await())
    }

    @Test
    fun aRequestSomeoneAnsweredBeforeIsNotAnsweredAgain() = runTest(UnconfinedTestDispatcher()) {
        val answer = async { link.rejectRequest(chat, "req-1", CommandId("cmd-1")) }
        link.stream("chat-1").push(SessionUpdate.CaughtUp(emptyList()))

        assertEquals(RejectOutcome.Settled(emptyList()), answer.await())
        assertTrue(link.callsOf(WsMethods.RespondPermission.type).isEmpty())
    }

    @Test
    fun aRejectSaysOnlyWhatIsKnown() = runTest(UnconfinedTestDispatcher()) {
        suspend fun outcome(): RejectOutcome {
            val answer = async { link.rejectRequest(chat, "req-1", CommandId("cmd-1")) }
            link.stream("chat-1").push(SessionUpdate.CaughtUp(listOf(request)))
            return answer.await()
        }
        link.refuse(WsMethods.RespondPermission.type, "already_resolved")
        assertEquals(RejectOutcome.Settled(emptyList()), outcome())
        link.refuse(WsMethods.RespondPermission.type, "forbidden")
        assertEquals(RejectOutcome.NotSent, outcome())
        link.failWith(WsMethods.RespondPermission.type, RequestFailure.Timeout)
        assertEquals(RejectOutcome.NotSure, outcome())
    }

    @Test
    fun aSilentComputerIsAFailedAnswerAndNotAnEndlessWait() = runTest {
        assertEquals(RejectOutcome.NotSent, link.rejectRequest(chat, "req-1", CommandId("cmd-1")))
        assertTrue(link.stream("chat-1").closed)
    }

    @Test
    fun whetherAChatWaitsComesFromItsActivity() = runTest(UnconfinedTestDispatcher()) {
        suspend fun waits(state: WatchUpdate): Boolean? {
            val answer = async { link.needsYou(chat) }
            link.watchFlow(WsWatchName.ChatActivity).emit(state)
            return answer.await()
        }
        fun activity(needsYou: Boolean) =
            WatchUpdate.ChatActivity(ChatActivityState(mapOf("chat-1" to ChatActivityRecord(busy = true, needsYou = needsYou, unread = false))))
        assertEquals(true, waits(activity(needsYou = true)))
        assertEquals(false, waits(activity(needsYou = false)))
        assertEquals(false, waits(WatchUpdate.ChatActivity(ChatActivityState(emptyMap()))), "a chat without a record has nothing open")
        assertEquals(null, waits(WatchUpdate.Resync))
    }
}
