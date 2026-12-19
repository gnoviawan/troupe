package dev.usetroupe.android.core.net.connect

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Browser-poll sign-in (`infra/connect/src/oauth.ts:216-245, 594-672`). Reply bodies are the
 * Worker's own shapes, not invented.
 */
class ConnectSignInTest : ConnectMockServerTest() {
    private val createdBody =
        """
        {"pollId":"poll_AbC123","pollSecret":"secret_9xY","startTicket":"ticket_7z","expiresAtMs":1700000600000}
        """.trimIndent()

    private val authenticatedBody =
        """
        {"status":"authenticated","sessionToken":"tcs_abcdefghijklmnop",
         "issuerPublicSpki":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE-issuer",
         "user":{"githubUserId":72639723,"githubLogin":"octocat",
                 "avatarUrl":"https://avatars.githubusercontent.com/u/1?v=4"},
         "entitlement":{"plan":"free","maxHosts":3,"activeHosts":1}}
        """.trimIndent()

    private val expiredBody =
        """
        {"status":"failed","code":"POLL_EXPIRED",
         "error":"Sign-in session expired or was cancelled. Please try again."}
        """.trimIndent()

    @Test
    fun startSignInPostsEmptyJsonAndBuildsTheStartUrl() = runBlocking {
        enqueue(200, createdBody)

        val start = client().startSignIn().successOrFail()

        assertEquals("poll_AbC123", start.pollId)
        assertEquals("secret_9xY", start.pollSecret)
        assertEquals(1_700_000_600_000L, start.expiresAtMs)
        assertEquals(
            server.url("/v1/auth/github/start?poll_ticket=ticket_7z").toString(),
            start.startUrl,
        )

        val request = takeRequest()
        assertEquals("POST", request.method)
        assertEquals("/v1/auth/poll", request.target)
        assertEquals("{}", request.body.utf8())
        assertEquals("application/json; charset=utf-8", request.headers["Content-Type"])
        assertNull(request.headers["Authorization"])
    }

    @Test
    fun startSignInToStringRedactsThePollSecretAndTicket() = runBlocking {
        enqueue(200, createdBody)

        val rendered = client().startSignIn().successOrFail().toString()

        assertFalse(rendered.contains("secret_9xY"))
        assertFalse(rendered.contains("ticket_7z"))
        assertTrue(rendered.contains("poll_AbC123"))
    }

    @Test
    fun pendingPollSendsTheSecretHeaderOnly() = runBlocking {
        enqueue(200, """{"status":"pending"}""")

        assertEquals(PollState.Pending, client().pollSignIn("poll_AbC123", "secret_9xY").successOrFail())

        val request = takeRequest()
        assertEquals("GET", request.method)
        assertEquals("/v1/auth/poll/poll_AbC123", request.target)
        assertEquals("secret_9xY", request.headers["X-Troupe-Poll-Secret"])
        assertNull(request.headers["Authorization"])
    }

    @Test
    fun authenticatedPollReturnsTheSessionAndRedactsTheToken() = runBlocking {
        enqueue(200, authenticatedBody)

        val authenticated = client().pollSignIn("poll_AbC123", "secret_9xY").successOrFail()
        assertTrue(authenticated is PollState.Authenticated)
        val session = (authenticated as PollState.Authenticated).session

        assertEquals("tcs_abcdefghijklmnop", session.sessionToken)
        assertEquals("MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE-issuer", session.issuerPublicSpki)
        assertEquals(72639723L, session.user.githubUserId)
        assertEquals("octocat", session.user.githubLogin)
        assertEquals("free", session.entitlement.plan)
        assertEquals(3, session.entitlement.maxHosts)
        assertEquals(1, session.entitlement.activeHosts)

        assertFalse(session.toString().contains("tcs_abcdefghijklmnop"))
        assertFalse(authenticated.toString().contains("tcs_abcdefghijklmnop"))
    }

    @Test
    fun expiredPollIsTerminal() = runBlocking {
        enqueue(410, expiredBody)

        assertEquals(PollState.Expired, client().pollSignIn("poll_AbC123", "secret_9xY").successOrFail())
    }

    @Test
    fun unusableSessionIsTerminalToo() = runBlocking {
        enqueue(
            410,
            """
            {"status":"failed","code":"POLL_SESSION_UNUSABLE",
             "error":"Sign-in session could not be completed. Please try again."}
            """.trimIndent(),
        )

        assertEquals(PollState.Expired, client().pollSignIn("poll_AbC123", "secret_9xY").successOrFail())
    }

    @Test
    fun deniedPollIsReportedAsDenied() = runBlocking {
        // No Worker path emits this code yet: a browser cancel is 410 POLL_EXPIRED
        // (oauth.ts:584-586, 626-632). The mapping is forward-compatible for an explicit refusal.
        enqueue(
            410,
            """
            {"status":"failed","code":"POLL_DENIED",
             "error":"Sign-in was denied in the browser. Please try again."}
            """.trimIndent(),
        )

        assertEquals(PollState.Denied, client().pollSignIn("poll_AbC123", "secret_9xY").successOrFail())
    }

    @Test
    fun wrongPollSecretIsAnUnauthorizedFailure() = runBlocking {
        enqueue(401, """{"error":"Missing or invalid poll secret","code":"POLL_SECRET_INVALID"}""")

        val error = client().pollSignIn("poll_AbC123", "wrong").errorOrFail()

        assertTrue(error is ConnectError.Unauthorized)
        assertEquals("POLL_SECRET_INVALID", (error as ConnectError.Unauthorized).code)
        assertFalse(error.message.orEmpty().contains("secret_9xY"))
    }

    @Test
    fun pollMovesFromPendingToAuthenticated() = runBlocking {
        enqueue(200, """{"status":"pending"}""")
        enqueue(200, authenticatedBody)
        val client = client()

        assertEquals(PollState.Pending, client.pollSignIn("poll_AbC123", "secret_9xY").successOrFail())
        val authenticated = client.pollSignIn("poll_AbC123", "secret_9xY").successOrFail()

        assertTrue(authenticated is PollState.Authenticated)
        assertEquals(2, server.requestCount)
    }

    @Test
    fun unknownPollStatusIsAProtocolFailure() = runBlocking {
        enqueue(200, """{"status":"surprising"}""")

        val error = client().pollSignIn("poll_AbC123", "secret_9xY").errorOrFail()

        assertTrue(error is ConnectError.Protocol)
    }
}
