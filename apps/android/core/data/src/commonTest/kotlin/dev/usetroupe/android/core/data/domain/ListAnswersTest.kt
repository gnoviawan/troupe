package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AnswerQuestionPayload
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatAskKind
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class ListAnswersTest : PlatformTest() {
    private val agent = AgentId("ag-1")
    private val yes = PermissionOption("yes", "Allow once", PermissionOptionKind.AllowOnce)
    private val no = PermissionOption("no", "Reject", PermissionOptionKind.RejectOnce)
    private val permission = ChatAsk(ChatAskKind.Permission, "perm-1", agent, options = listOf(yes, no))
    private val question = ChatAsk(ChatAskKind.Question, "q-1", agent)

    private fun TestScope.answers(link: FakeHostLink) = ListAnswers(
        ChatActions(
            link = link,
            agents = AgentsRepository(link, backgroundScope),
            picker = PickerRepository(link, backgroundScope),
            scope = backgroundScope,
        ),
    )

    @Test
    fun `allow reject and cancel answer the request by its id`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.RespondPermission, Empty)
        val answers = answers(link)

        assertEquals(ListAnswer.Done, answers.permission(permission, permission.allowOption))
        assertEquals(ListAnswer.Done, answers.permission(permission, permission.rejectOption))
        assertEquals(ListAnswer.Done, answers.permission(permission, null))

        assertEquals(
            listOf<Any?>(
                RespondPermissionPayload(agent, "perm-1", "yes"),
                RespondPermissionPayload(agent, "perm-1", "no"),
                RespondPermissionPayload(agent, "perm-1", null),
            ),
            link.callsOf(WsRequestType.RespondPermission).map { it.payload },
        )
    }

    @Test
    fun `a question takes its values and a dismissal sends none`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.AnswerQuestion, Empty)
        val answers = answers(link)

        assertEquals(ListAnswer.Done, answers.question(question, listOf("Stable only")))
        assertEquals(ListAnswer.Done, answers.question(question, null))

        assertEquals(
            listOf<Any?>(AnswerQuestionPayload(agent, "q-1", listOf("Stable only")), AnswerQuestionPayload(agent, "q-1", null)),
            link.callsOf(WsRequestType.AnswerQuestion).map { it.payload },
        )
    }

    @Test
    fun `each refusal says what became of the answer`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val answers = answers(link)
        val outcomes = mapOf(
            "already_resolved" to ListAnswer.Gone,
            "stale" to ListAnswer.Gone,
            "duplicate" to ListAnswer.Gone,
            "forbidden" to ListAnswer.NotAllowed,
            "APPROVE_NOT_ALLOWED" to ListAnswer.NotAllowed,
            "permission_denied" to ListAnswer.Refused("not one of the options"),
        )
        for ((code, outcome) in outcomes) {
            link.refuse(WsRequestType.RespondPermission, code, "not one of the options")
            link.refuse(WsRequestType.AnswerQuestion, code, "not one of the options")
            assertEquals(outcome, answers.permission(permission, yes), "permission: $code")
            assertEquals(outcome, answers.question(question, listOf("a")), "question: $code")
        }

        link.failWith(WsRequestType.RespondPermission, RequestFailure.Closed)
        link.failWith(WsRequestType.AnswerQuestion, RequestFailure.Closed)
        assertEquals(ListAnswer.Lost, answers.permission(permission, yes))
        assertEquals(ListAnswer.Lost, answers.question(question, listOf("a")))
    }
}
