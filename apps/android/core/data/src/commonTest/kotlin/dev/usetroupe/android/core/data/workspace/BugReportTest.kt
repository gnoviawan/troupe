package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** The bug report routes as `web/diagnostics_api.rs` answers them, and the report text. */
class BugReportTest {
    private val sent = mutableListOf<HttpInvokeRequest>()
    private val replies = ArrayDeque<WsResult<HttpInvokeReply>>()
    private val api = BugReportApi(
        WorkspaceHttp { request ->
            sent += request
            replies.removeFirst()
        },
    )

    private fun answer(body: String) {
        replies.addLast(WsResult.Ok(HttpInvokeReply(200, emptyMap(), Base64.encode(body.encodeToByteArray()))))
    }

    private val phone = PhoneDiagnostics("0.1.0", "Android 15", "route relay ok")

    @Test
    fun collectPostsToDiagnosticsAndReadsTheContext() = runTest {
        answer(
            """{"success":true,"data":{"appVersion":"0.7.0","os":"linux","arch":"x86_64","channel":"stable",""" +
                """"runId":"r1","collectedAt":"2026-12-21T00:00:00Z","logAvailable":true,"logTruncated":false,"logTail":"line"}}""",
        )

        val context = api.collect()

        assertEquals("POST", sent.single().method)
        assertEquals("/log/diagnostics", sent.single().path)
        assertEquals("0.7.0", context?.appVersion)
        assertEquals("line", context?.logTail)
    }

    @Test
    fun aRefusedOrLostCollectIsNull() = runTest {
        answer("""{"success":false,"error":"local only","code":"FORBIDDEN"}""")
        assertNull(api.collect())
        replies.addLast(WsResult.Failed(RequestFailure.Timeout))
        assertNull(api.collect())
    }

    @Test
    fun submitSendsTitleAndBodyAndReadsTheOutcome() = runTest {
        answer("""{"success":true,"data":{"kind":"submitted","issueUrl":"https://github.com/o/r/issues/9"}}""")
        assertEquals(BugReportOutcome.Submitted("https://github.com/o/r/issues/9"), api.submit("Crash", "body"))
        val json = Json.parseToJsonElement(Base64.decode(sent.single().bodyB64!!).decodeToString()).jsonObject
        assertEquals("/log/report-bug", sent.single().path)
        assertEquals("Crash", json["title"]!!.jsonPrimitive.content)
        assertEquals("body", json["body"]!!.jsonPrimitive.content)

        answer("""{"success":true,"data":{"kind":"unavailable","reason":"gh is not signed in"}}""")
        assertEquals(BugReportOutcome.NotFiled("gh is not signed in"), api.submit("Crash", "body"))

        replies.addLast(WsResult.Failed(RequestFailure.Closed))
        assertEquals(BugReportOutcome.NotFiled(null), api.submit("Crash", "body"))
    }

    @Test
    fun theMarkdownCarriesBothSidesAndALogFenceTheLogCannotClose() {
        val host = BugReportContext(appVersion = "0.7.0", channel = "stable", os = "linux", arch = "x86_64", logAvailable = true, logTail = "a ```` b")
        val text = BugReportText.markdown(" Crash ", "", phone, host)

        assertTrue(text.startsWith("## Crash\n\n_No description provided._"))
        assertTrue("- **Troupe for Android:** 0.1.0 (Android 15)" in text)
        assertTrue("- **Troupe:** 0.7.0 (stable)" in text)
        assertTrue("`````text\na ```` b\n`````" in text)
        assertTrue("route relay ok" in text)
    }

    @Test
    fun withoutHostDiagnosticsTheReportSaysSo() {
        val text = BugReportText.markdown("Crash", "It froze", phone, host = null)
        assertTrue("_The computer's diagnostics were unavailable" in text)
        assertTrue("- **Troupe:**" !in text)
    }

    @Test
    fun aLongBodyLeavesTheUrlWithAPointerToTheClipboard() {
        val short = BugReportText.issueUrl("Crash it", "small body")
        assertEquals("${BugReportText.ISSUE_NEW_URL}?title=Crash%20it&body=small%20body", short)
        val long = BugReportText.issueUrl("Crash", "x".repeat(9000))
        assertTrue(long.length <= BugReportText.ISSUE_URL_MAX_CHARS)
        assertTrue("clipboard" in long)
    }
}
