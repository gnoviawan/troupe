package dev.usetroupe.android.core.model

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull

/** Every request and event about devices against the recorded host frames. */
class DevicesGoldenTest {
    private fun assertRequest(label: String, built: WsRequest) {
        val recorded = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, label))
        assertEquals(recorded.type, built.type)
        assertSameJson(label, recorded.payload, built.payload)
        assertNull(built.commandId, "$label is not ledgered")
    }

    private fun <R> reply(label: String, method: WsMethod<*, R>): R =
        method.decodeReply(WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, label)) as WsReply.Ok)

    @Test
    fun theRequestsAreTheRecordedOnes() {
        assertRequest("devices.list", DeviceMethods.List.request("r", Empty))
        assertRequest(
            "devices.approve",
            DeviceMethods.Approve.request("r", DevicesApprovePayload(DeviceId("device-pending"), "123456", DeviceAccess.FullControl)),
        )
        assertRequest("devices.reject", DeviceMethods.Reject.request("r", DeviceIdPayload(DeviceId("device-pending"))))
        assertRequest(
            "devices.set_access",
            DeviceMethods.SetAccess.request("r", DevicesSetAccessPayload(DeviceId("device-approved"), DeviceAccess.FullControl)),
        )
        assertRequest("devices.revoke", DeviceMethods.Revoke.request("r", DeviceIdPayload(DeviceId("device-a"))))
        assertRequest("pairing.create", DeviceMethods.CreatePairing.request("r", PairingCreatePayload(DeviceAccess.ViewOnly)))
    }

    @Test
    fun theRepliesType() {
        val phone = DevicePublic(
            id = DeviceId("device-a"),
            name = "Alice phone",
            platform = "ios",
            firstSeen = 1000,
            lastSeen = 2000,
            access = DeviceAccess.FullControl,
            approval = DeviceApproval.Approved,
            revoked = false,
            canApprove = true,
        )
        assertEquals(listOf(phone), reply("devices.list", DeviceMethods.List))
        assertEquals("Bob laptop", reply("devices.approve", DeviceMethods.Approve).name)
        assertEquals(DeviceAccess.FullControl, reply("devices.set_access", DeviceMethods.SetAccess).access)
        assertEquals(DeviceId("device-pending"), reply("devices.reject", DeviceMethods.Reject).deviceId)
        assertEquals(DeviceId("device-a"), reply("devices.revoke", DeviceMethods.Revoke).deviceId)
        assertEquals(30_000, reply("pairing.create", DeviceMethods.CreatePairing).expiresAt)
    }

    @Test
    fun theOptionalFieldsOfADeviceAreRead() {
        val device = TroupeJson.decodeFromString(
            DevicePublic.serializer(),
            """{"id":"d","name":"n","platform":"p","firstSeen":1,"lastSeen":2,"access":"view-only","approval":"approved",
               "revoked":false,"origin":"compat","compat":true,"requiresTokenRotation":true,"canApprove":true,"changesRequested":true,"later":1}""",
        )
        assertEquals(DeviceOrigin.Compat, device.origin)
        assertEquals(true, device.changesRequested)
    }

    @Test
    fun theEventCarriesTheCode() {
        val event = WsCodec.decodeServerFrame(Fixtures.frame(EVENTS, "device.paired")) as WsEvent
        val paired = checkNotNull(DeviceEvents.paired(event))
        assertEquals(DeviceId("device-new"), paired.device.id)
        assertEquals(DeviceApproval.Pending, paired.device.approval)
        assertEquals("123456", paired.approvalCode)
        for (label in listOf("device.approved", "device.revoked", "device.enrolled")) {
            val other = WsCodec.decodeServerFrame(Fixtures.frame(EVENTS, label)) as WsEvent
            assertEquals(true, other.type in DeviceEvents.all, label)
            assertNull(DeviceEvents.paired(other), label)
        }
    }

    @Test
    fun noTextHasTheCodeOrTheLink() {
        val event = WsCodec.decodeServerFrame(Fixtures.frame(EVENTS, "device.paired")) as WsEvent
        assertFalse("123456" in DeviceEvents.paired(event).toString())
        assertFalse("123456" in DevicesApprovePayload(DeviceId("d"), "123456", DeviceAccess.ViewOnly).toString())
        assertFalse("pair=" in reply("pairing.create", DeviceMethods.CreatePairing).toString())
    }
}
