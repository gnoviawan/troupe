package dev.usetroupe.android.core.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** `push.*` against the host frames in `ws-request.json` and `ws-reply.json`. */
class PushGoldenTest {
    private fun request(name: String) = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, name))

    private fun reply(name: String) = WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, name)) as WsReply.Ok

    @Test
    fun theRequestsAreTheHostsFrames() {
        val config = request("push.config")
        assertEquals(config, PushMethods.Config.request(config.id, Empty))

        val subscribe = request("push.subscribe")
        val payload = PushMethods.Subscribe.decodePayload(subscribe)
        assertEquals("https://8.8.8.8/push", payload.subscription.endpoint)
        assertEquals("AAAAAAAAAAAAAAAAAAAAAA", payload.subscription.keys.auth)
        assertEquals("https://phone.example", payload.origin)
        assertTrue(payload.hideContent)
        assertSameJson("push.subscribe payload", subscribe.payload, PushMethods.Subscribe.request(subscribe.id, payload).payload)

        val unsubscribe = request("push.unsubscribe")
        assertSameJson(
            "push.unsubscribe payload",
            unsubscribe.payload,
            PushMethods.Unsubscribe.request(unsubscribe.id, PushUnsubscribePayload("subscription-1")).payload,
        )
    }

    @Test
    fun theRepliesDecode() {
        assertEquals(PushConfigReply("public-key", supported = true), PushMethods.Config.decodeReply(reply("push.config")))
        assertEquals("subscription-1", PushMethods.Subscribe.decodeReply(reply("push.subscribe")).id)
        assertEquals(Empty, PushMethods.Unsubscribe.decodeReply(reply("push.unsubscribe")))
    }

    @Test
    fun hideContentGoesOutAlsoWhenItIsFalse() {
        val built = PushMethods.Subscribe.request("1", PushSubscribePayload(PushSubscription("https://p.example/1", PushKeys("p", "a")), "https://o.example", false))
        assertTrue("\"hideContent\":false" in built.payload.toString())
    }

    @Test
    fun theKindsAreWordsAndAnEmptyListIsSaid() {
        fun payload(kinds: List<PushKind>?) =
            PushMethods.Subscribe.request("1", PushSubscribePayload(PushSubscription("https://p.example/1", PushKeys("p", "a")), "https://o.example", false, kinds)).payload.toString()
        assertTrue("\"kinds\":[\"question-waiting\",\"turn-failed\"]" in payload(listOf(PushKind.QuestionWaiting, PushKind.TurnFailed)))
        assertTrue("\"kinds\":[]" in payload(emptyList()))
        assertFalse("kinds" in payload(null))
    }

    @Test
    fun keysAndEndpointStayOutOfLogs() {
        val subscription = PushSubscription("https://p.example/secret", PushKeys("public", "auth-secret"))
        assertFalse("secret" in subscription.toString())
        assertFalse("secret" in subscription.keys.toString())
    }

    @Test
    fun aMessageDecodesWithTheFieldsThePhoneUses() {
        val json = """
            {"v":1,"eventId":"req-1","hostId":"host-a","chatId":"chat-1","kind":"permission-needed",
            "url":"/?chat=chat-1","title":"Clean up the build cache",
            "body":"Approval needed: rm -rf build","actions":[{"action":"approve","title":"Approve"}],"answerToken":"t"}
        """.trimIndent()
        assertEquals(
            PushPayload(1, "req-1", "host-a", "chat-1", PushKind.PermissionNeeded, "Clean up the build cache", "Approval needed: rm -rf build"),
            PushPayload.decode(json),
        )
    }

    @Test
    fun anotherVersionOrNoJsonIsNoMessage() {
        assertNull(PushPayload.decode("""{"v":2,"eventId":"e","hostId":"h","kind":"turn-finished","title":"t","body":"b"}"""))
        assertNull(PushPayload.decode("not json"))
    }
}
