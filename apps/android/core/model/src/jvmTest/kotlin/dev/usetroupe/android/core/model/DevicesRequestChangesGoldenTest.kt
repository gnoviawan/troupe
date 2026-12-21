package dev.usetroupe.android.core.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** `devices.request_changes` against the recorded host frames (`ws-request.json`, `ws-reply.json`). */
class DevicesRequestChangesGoldenTest {
    @Test
    fun theRequestIsAnEmptyObjectWithNoCommandId() {
        val recorded = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, "devices.request_changes"))
        val built = WsMethods.DevicesRequestChanges.request(recorded.id, Empty)
        assertEquals(WsRequestType("devices.request_changes"), built.type)
        assertSameJson("devices.request_changes payload", recorded.payload, built.payload)
        assertNull("not ledgered, so no command id", built.commandId)
    }

    @Test
    fun theReplyCarriesTheCodeButItsTextDoesNot() {
        val reply = WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, "devices.request_changes")) as WsReply.Ok
        val typed = WsMethods.DevicesRequestChanges.decodeReply(reply)
        assertEquals(DeviceId("device-connect-viewer"), typed.deviceId)
        assertEquals("482913", typed.approvalCode)
        assertFalse("toString redacts the code", "482913" in typed.toString())
    }

    @Test
    fun theAuthenticateReplyRedactsAnOpenRequestsCode() {
        val reply = DeviceAuthenticateReply(
            version = DEVICE_AUTH_VERSION,
            host = AuthHost("h", "Studio", "spki", 1),
            device = AuthDevice(DeviceId("d"), DeviceApproval.Approved, DeviceAccess.ViewOnly),
            capabilities = DeviceAuthCapabilities(write = false, hostLocal = false),
            approvalCode = "482913",
            changesRequested = true,
        )
        assertFalse("482913" in reply.toString())
        assertTrue("changesRequested=true" in reply.toString())
    }
}
