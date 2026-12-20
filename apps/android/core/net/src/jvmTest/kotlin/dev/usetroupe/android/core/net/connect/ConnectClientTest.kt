package dev.usetroupe.android.core.net.connect

import dev.usetroupe.android.core.net.crypto.Base64Url
import dev.usetroupe.android.core.net.crypto.ConnectDpop
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.P256
import java.util.Base64
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Account, fleet, grants and logout against `infra/connect/src/app.ts`. Every reply body below
 * is the shape those handlers actually return.
 */
class ConnectClientTest : ConnectMockServerTest() {
    /** Verbatim production reply (`/root/mobile-research/reports/connect-relay.md` §1.1). */
    private val metaBody =
        """
        {"connectPublicUrl":"https://connect.usetroupe.dev",
         "appPublicUrl":"https://app.usetroupe.dev",
         "issuerPublicSpki":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEUaffY4mi7plhi0IVL6NAy8W-8mN-8XsgOgpvEjBoaARaAgOBDprCFEevSsvXMvw5HqNBRG63HW4dxQpC5kDC7g",
         "defaultMaxHosts":3,"proMaxHosts":15,"devAuthEnabled":false}
        """.trimIndent()

    private val meBody =
        """
        {"user":{"githubUserId":72639723,"githubLogin":"octocat","avatarUrl":null},
         "entitlement":{"githubUserId":72639723,"plan":"pro","maxHosts":15,
                        "overrideMaxHosts":null,"billingCustomerId":null,
                        "updatedAtMs":1700000000000},
         "activeHosts":2,
         "issuerPublicSpki":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE-issuer"}
        """.trimIndent()

    /** Two hosts as `GET /v1/fleet` builds them (`app.ts:486-538`), relay route last. */
    private val fleetBody =
        """
        {"user":{"githubUserId":72639723,"githubLogin":"octocat","avatarUrl":null},
         "entitlement":{"plan":"free","maxHosts":3,"activeHosts":2},
         "issuerPublicSpki":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE-issuer",
         "hosts":[
           {"hostId":"host-lan","displayName":"Studio Mac","publicSpki":"spki-a",
            "e2eeOnly":false,"online":true,"relayConnected":true,
            "lastSeenAtMs":1766000000000,"managedHostname":"studio.usetroupe.dev",
            "routes":[
              {"url":"http://192.168.1.20:8787","kind":"lan","source":"advertised"},
              {"url":"https://studio.example.com","kind":"custom","source":"advertised"},
              {"url":"https://studio.usetroupe.dev","kind":"tunnel","source":"advertised"},
              {"url":"https://connect.usetroupe.dev","kind":"relay","source":"advertised"}],
            "repos":["acme/box"]},
           {"hostId":"host-e2ee","displayName":"Locked Box","publicSpki":"spki-b",
            "e2eeOnly":true,"online":false,"relayConnected":false,
            "lastSeenAtMs":1765000000000,"managedHostname":null,
            "routes":[
              {"url":"http://100.64.0.5:8787","kind":"tailnet","source":"advertised"},
              {"url":"https://connect.usetroupe.dev","kind":"relay","source":"advertised"}],
            "repos":[]}],
         "pendingRequests":[
           {"requestId":"req-1","code":"123456","hostId":"host-lan",
            "displayName":"Studio Mac","createdAtMs":1766000000000,
            "expiresAtMs":1766600000000}]}
        """.trimIndent()

    private val grantBody =
        """
        {"connectGrant":"grant-value","expiresAtMs":1700000300000,
         "hostId":"host-lan","hostPublicSpki":"spki-a"}
        """.trimIndent()

    private val expectedRouteOrder =
        listOf(
            "http://192.168.1.20:8787",
            "https://studio.example.com",
            "https://studio.usetroupe.dev",
            "https://connect.usetroupe.dev",
        )

    @Test
    fun metaReadsPublicConfigWithoutASession() = runBlocking {
        enqueue(200, metaBody)

        val meta = client().meta().successOrFail()

        assertEquals("https://connect.usetroupe.dev", meta.connectPublicUrl)
        assertEquals("https://app.usetroupe.dev", meta.appPublicUrl)
        assertTrue(meta.issuerPublicSpki.startsWith("MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE"))
        assertEquals(3, meta.defaultMaxHosts)
        assertEquals(15, meta.proMaxHosts)
        assertFalse(meta.devAuthEnabled)

        val request = takeRequest()
        assertEquals("GET", request.method)
        assertEquals("/v1/meta", request.target)
        assertNull(request.headers["Authorization"])
    }

    @Test
    fun meSendsTheBearerSessionAndFillsActiveHosts() = runBlocking {
        enqueue(200, meBody)

        val account = client().me("tcs_secret").successOrFail()

        assertEquals("octocat", account.user.githubLogin)
        assertEquals("pro", account.entitlement.plan)
        assertEquals(15, account.entitlement.maxHosts)
        assertEquals(2, account.activeHosts)
        assertEquals(2, account.entitlement.activeHosts)

        val request = takeRequest()
        assertEquals("GET", request.method)
        assertEquals("/v1/me", request.target)
        assertEquals("Bearer tcs_secret", request.headers["Authorization"])
    }

    @Test
    fun meMapsAnExpiredSessionToUnauthorizedWithoutLeakingTheToken() = runBlocking {
        enqueue(401, """{"error":"Unauthorized","code":"UNAUTHORIZED"}""")

        val error = client().me("tcs_expired_secret").errorOrFail()

        assertTrue(error is ConnectError.Unauthorized)
        assertEquals("UNAUTHORIZED", (error as ConnectError.Unauthorized).code)
        assertEquals("Unauthorized (code UNAUTHORIZED)", error.message)
        assertFalse(error.toString().contains("tcs_expired_secret"))
    }

    @Test
    fun fleetKeepsTheServerRouteOrderWithTheRelayLast() = runBlocking {
        enqueue(200, fleetBody)

        val fleet = client().fleet("tcs_secret").successOrFail()

        assertEquals(2, fleet.hosts.size)
        assertEquals(2, fleet.entitlement.activeHosts)

        val host = fleet.hosts.first()
        assertEquals("host-lan", host.hostId)
        assertEquals("Studio Mac", host.displayName)
        assertEquals("spki-a", host.publicSpki)
        assertTrue(host.online)
        assertTrue(host.relayConnected)
        assertEquals("studio.usetroupe.dev", host.managedHostname)
        assertEquals(expectedRouteOrder, host.routes.map { it.url })
        assertEquals(ConnectRouteKind.LAN, host.routes[0].kind)
        assertEquals(ConnectRouteKind.TUNNEL, host.routes[2].kind)
        assertEquals(expectedRouteOrder.last(), host.relayRoute?.url)
        assertEquals(3, host.directRoutes.size)
        assertTrue(host.routes.last().isRelay)

        val request = takeRequest()
        assertEquals("GET", request.method)
        assertEquals("/v1/fleet", request.target)
        assertEquals("Bearer tcs_secret", request.headers["Authorization"])
    }

    @Test
    fun fleetOnlyOffersDirectRoutesToAnE2eeOnlyHost() = runBlocking {
        enqueue(200, fleetBody)

        val host = client().fleet("tcs_secret").successOrFail().hosts[1]

        assertEquals("host-e2ee", host.hostId)
        assertTrue(host.e2eeOnly)
        assertFalse(host.online)
        assertNull(host.managedHostname)
        assertEquals(
            listOf(
                "http://100.64.0.5:8787",
                "https://connect.usetroupe.dev",
            ),
            host.routes.map { it.url },
        )
        assertEquals(1, host.directRoutes.size)
    }

    @Test
    fun fleetCarriesPendingHostRequests() = runBlocking {
        enqueue(200, fleetBody)

        val pending = client().fleet("tcs_secret").successOrFail().pendingRequests.single()

        assertEquals("req-1", pending.requestId)
        assertEquals("123456", pending.code)
        assertEquals("host-lan", pending.hostId)
        assertEquals(1_766_600_000_000L, pending.expiresAtMs)
    }

    @Test
    fun fleetKeepsAnUnknownRouteKindInsteadOfFailingTheReply() = runBlocking {
        enqueue(
            200,
            """
            {"user":{"githubUserId":1,"githubLogin":"a","avatarUrl":null},
             "entitlement":{"plan":"free","maxHosts":3,"activeHosts":1},
             "issuerPublicSpki":"issuer",
             "hosts":[{"hostId":"h","displayName":"H","publicSpki":"spki",
                       "routes":[{"url":"https://x.example","kind":"quantum","source":"advertised"}]}],
             "pendingRequests":[]}
            """.trimIndent(),
        )

        val route = client().fleet("tcs_secret").successOrFail().hosts.single().routes.single()

        assertEquals(ConnectRouteKind.UNKNOWN, route.kind)
        assertEquals("https://x.example", route.url)
    }

    @Test
    fun createGrantSendsADpopProofBoundToTheDeviceKey() = runBlocking {
        enqueue(200, grantBody)
        val signer = RecordingSigner()

        val grant =
            client(clock = { FIXED_NOW_MS })
                .createGrant("tcs_secret", "host-lan", signer)
                .successOrFail()

        assertEquals("grant-value", grant.connectGrant)
        assertEquals("spki-a", grant.hostPublicSpki)
        assertEquals(1_700_000_300_000L, grant.expiresAtMs)
        assertFalse(grant.toString().contains("grant-value"))

        val request = takeRequest()
        assertEquals("POST", request.method)
        assertEquals("/v1/grants", request.target)
        assertEquals("Bearer tcs_secret", request.headers["Authorization"])
        assertEquals("application/json; charset=utf-8", request.headers["Content-Type"])
        assertEquals("""{"hostId":"host-lan"}""", request.bodyText())

        val dpop = request.headers["X-Troupe-Dpop"].orEmpty().split(".")
        assertEquals(2, dpop.size)
        assertEquals("troupe-connect-dpop-v1\n${dpop[0]}", signer.signingInput)

        val claims =
            Json.parseToJsonElement(
                String(Base64.getUrlDecoder().decode(dpop[0]), Charsets.UTF_8)
            ).jsonObject
        assertEquals("POST", claims["htm"]?.jsonPrimitive?.content)
        assertEquals("/v1/grants", claims["htu"]?.jsonPrimitive?.content)
        assertEquals(FIXED_NOW_MS, claims["iat"]?.jsonPrimitive?.long)
        assertEquals(signer.publicSpki, claims["publicSpki"]?.jsonPrimitive?.content)
        assertTrue((claims["jti"]?.jsonPrimitive?.content ?: "").length >= 8)

        // The Worker checks the proof with the device key from the claims (crypto.ts:138-173).
        val signature = Base64Url.decode(dpop[1])
        assertEquals(64, signature.size)
        assertTrue(
            EcdsaP1363.verify(
                P256.parseSpki(signer.publicSpki),
                ConnectDpop.transcript(dpop[0]).encodeToByteArray(),
                signature,
            )
        )
    }

    @Test
    fun createGrantMapsAHostOutsideTheAccountToNotFound() = runBlocking {
        enqueue(404, """{"error":"Host not found on account","code":"HOST_NOT_FOUND"}""")

        val error =
            client().createGrant("tcs_secret", "host-other", RecordingSigner()).errorOrFail()

        assertTrue(error is ConnectError.NotFound)
        assertEquals("HOST_NOT_FOUND", (error as ConnectError.NotFound).code)
    }

    @Test
    fun createGrantReportsAReplayedDpopAsUnauthorized() = runBlocking {
        enqueue(401, """{"error":"Replayed DPoP jti","code":"DPOP_REPLAY"}""")

        val error =
            client().createGrant("tcs_secret", "host-lan", RecordingSigner()).errorOrFail()

        assertTrue(error is ConnectError.Unauthorized)
        assertEquals("DPOP_REPLAY", (error as ConnectError.Unauthorized).code)
    }

    @Test
    fun aRateLimitCarriesRetryAfterSeconds() = runBlocking {
        // The relay edge's refusal body and header (infra/connect/src/worker.ts:311-320).
        enqueue(
            429,
            "Too many relay connections to this host; try again shortly",
            mapOf("Retry-After" to "30"),
        )

        val error = client().fleet("tcs_secret").errorOrFail()

        assertTrue(error is ConnectError.RateLimited)
        assertEquals(30L, (error as ConnectError.RateLimited).retryAfterSeconds)
    }

    @Test
    fun aServerErrorIsTypedAndRetryable() = runBlocking {
        enqueue(503, "Host relay tunnel offline")

        val error = client().meta().errorOrFail()

        assertTrue(error is ConnectError.ServerError)
        assertEquals(503, (error as ConnectError.ServerError).status)
    }

    @Test
    fun logoutPostsTheSessionAndAcceptsTheOkReply() = runBlocking {
        enqueue(200, """{"ok":true}""")

        client().logout("tcs_secret").successOrFail()

        val request = takeRequest()
        assertEquals("POST", request.method)
        assertEquals("/v1/auth/logout", request.target)
        assertEquals("Bearer tcs_secret", request.headers["Authorization"])
        assertEquals("{}", request.bodyText())
    }

    @Test
    fun anUnreachableServerIsATypedNetworkFailure() = runBlocking {
        val error =
            ConnectClient(connectUrl = "http://127.0.0.1:1", http = OkHttpTransport()).meta().errorOrFail()

        assertTrue(error is ConnectError.Network)
        assertTrue((error as ConnectError.Network).cause is java.io.IOException)
    }
}
