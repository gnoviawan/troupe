package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceEvents
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.DeviceIdPayload
import dev.usetroupe.android.core.model.DeviceMethods
import dev.usetroupe.android.core.model.DevicePairedEvent
import dev.usetroupe.android.core.model.DevicePublic
import dev.usetroupe.android.core.model.DevicesApprovePayload
import dev.usetroupe.android.core.model.PairingCreatePayload
import dev.usetroupe.android.core.model.PairingCreateReply
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

class DevicesRepositoryTest : PlatformTest() {
    private val link = FakeHostLink()

    private fun device(
        id: String,
        name: String = id,
        approval: DeviceApproval = DeviceApproval.Approved,
        access: DeviceAccess = DeviceAccess.ViewOnly,
        revoked: Boolean = false,
        changesRequested: Boolean = false,
    ) = DevicePublic(DeviceId(id), name, "Linux", 1, 2, access, approval, revoked, changesRequested = changesRequested)

    private val waiting = device("new", "Firefox on Linux", DeviceApproval.Pending)

    private fun TestScope.repository() = DevicesRepository(link, backgroundScope).also { runCurrent() }

    private fun DevicesRepository.ready() = (state.value as DevicesState.Ready).devices

    private suspend fun paired(device: DevicePublic, code: String?) = link.hostEvents.emit(
        WsEvent(null, 0, DeviceEvents.Paired, TroupeJson.encodeToJsonElement(DevicePairedEvent.serializer(), DevicePairedEvent(device, code))),
    )

    @Test
    fun `a device that asks shows with its code though the page was never open`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(waiting))
        val repo = repository()
        paired(waiting, "482913")
        runCurrent()

        val device = repo.ready().single()
        assertEquals(DeviceAsk.Connect, device.ask)
        assertEquals("482913", device.code)
        assertFalse("482913" in repo.state.value.toString())
    }

    @Test
    fun `a code this phone missed is left empty and not guessed`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(waiting, device("viewer", changesRequested = true)))
        val repo = repository()
        repo.refresh()
        assertEquals(listOf(DeviceAsk.Connect, DeviceAsk.MakeChanges), repo.ready().map { it.ask })
        assertEquals(listOf(null, null), repo.ready().map { it.code })
    }

    @Test
    fun `removed and rejected devices are not in the list`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(device("a"), device("b", revoked = true), device("c", approval = DeviceApproval.Rejected)))
        val repo = repository()
        repo.refresh()
        assertEquals(listOf("a"), repo.ready().map { it.id.value })
    }

    @Test
    fun `approve sends the picked access and the code`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(waiting))
        link.respond(DeviceMethods.Approve.type, device("new"))
        val repo = repository()
        assertEquals(DeviceResult.Done, repo.approve(DeviceId("new"), "482913", DeviceAccess.ViewOnly))
        assertEquals(
            DevicesApprovePayload(DeviceId("new"), "482913", DeviceAccess.ViewOnly),
            link.callsOf(DeviceMethods.Approve.type).single().payload,
        )
    }

    @Test
    fun `a wrong code is dropped so the next one is typed`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(waiting))
        link.refuse(DeviceMethods.Approve.type, "DEVICE_APPROVAL_CODE_INVALID")
        val repo = repository()
        paired(waiting, "482913")
        runCurrent()
        assertEquals(DeviceResult.WrongCode, repo.approve(DeviceId("new"), "482913", DeviceAccess.ViewOnly))
        runCurrent()
        assertNull(repo.ready().single().code)
    }

    @Test
    fun `a wrong code does not drop the newer one the device shows by then`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(waiting))
        link.refuse(DeviceMethods.Approve.type, "DEVICE_APPROVAL_CODE_INVALID")
        val repo = repository()
        paired(waiting, "482913")
        paired(waiting, "111222")
        runCurrent()
        assertEquals(DeviceResult.WrongCode, repo.approve(DeviceId("new"), "482913", DeviceAccess.ViewOnly))
        runCurrent()
        assertEquals("111222", repo.ready().single().code)
    }

    @Test
    fun `reject and remove name the device`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, emptyList<DevicePublic>())
        link.respond(DeviceMethods.Reject.type, DeviceIdPayload(DeviceId("new")))
        link.refuse(DeviceMethods.Revoke.type, "DEVICE_NOT_FOUND")
        val repo = repository()
        assertEquals(DeviceResult.Done, repo.reject(DeviceId("new")))
        assertEquals(DeviceResult.Gone, repo.remove(DeviceId("old")))
        assertEquals(DeviceIdPayload(DeviceId("new")), link.callsOf(DeviceMethods.Reject.type).single().payload)
        assertEquals(DeviceIdPayload(DeviceId("old")), link.callsOf(DeviceMethods.Revoke.type).single().payload)
    }

    @Test
    fun `an accepted change shows though the list cannot be read again`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(waiting, device("a")))
        link.respond(DeviceMethods.SetAccess.type, device("a", access = DeviceAccess.FullControl))
        link.respond(DeviceMethods.Reject.type, DeviceIdPayload(DeviceId("new")))
        link.respond(DeviceMethods.Revoke.type, DeviceIdPayload(DeviceId("a")))
        val repo = repository()
        repo.refresh()
        link.failWith(DeviceMethods.List.type, RequestFailure.Closed)
        repo.setAccess(DeviceId("a"), DeviceAccess.FullControl)
        assertEquals(DeviceAccess.FullControl, repo.ready().last().access)
        repo.reject(DeviceId("new"))
        assertEquals(listOf("a"), repo.ready().map { it.id.value })
        repo.remove(DeviceId("a"))
        assertEquals(emptyList(), repo.ready())
    }

    @Test
    fun `a phone that may only look and an older computer are told apart`() = runTest(UnconfinedTestDispatcher()) {
        val repo = repository()
        link.refuse(DeviceMethods.List.type, "DEVICE_MANAGEMENT_FORBIDDEN")
        repo.refresh()
        assertEquals(DevicesState.NotAllowed, repo.state.value)
        link.refuse(DeviceMethods.List.type, "not_implemented")
        repo.refresh()
        assertEquals(DevicesState.Unsupported, repo.state.value)
    }

    /** v0.7.0 lists devices and cannot change what one may do. */
    @Test
    fun `a computer that knows the list but not the change is too old`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(device("a")))
        link.refuse(DeviceMethods.SetAccess.type, "not_implemented")
        val repo = repository()
        assertEquals(DeviceResult.TooOld, repo.setAccess(DeviceId("a"), DeviceAccess.FullControl))
        runCurrent()
        assertEquals(DeviceAccess.ViewOnly, repo.ready().single().access)
    }

    @Test
    fun `a dropped connection keeps the list and says nothing about what came of a change`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.List.type, listOf(device("a")))
        val repo = repository()
        repo.refresh()
        link.failWith(DeviceMethods.List.type, RequestFailure.Closed)
        link.failWith(DeviceMethods.SetAccess.type, RequestFailure.Closed)
        assertEquals(DeviceResult.Failed(null), repo.setAccess(DeviceId("a"), DeviceAccess.FullControl))
        assertEquals(listOf("a"), repo.ready().map { it.id.value })
    }

    @Test
    fun `a new device's link asks for view only`() = runTest(UnconfinedTestDispatcher()) {
        link.respond(DeviceMethods.CreatePairing.type, PairingCreateReply("https://studio.example/#pair=secret", 30_000))
        val repo = repository()
        val made = repo.createPairing()
        assertEquals(PairingResult.Ready("https://studio.example/#pair=secret"), made)
        assertFalse("secret" in made.toString())
        assertEquals(PairingCreatePayload(DeviceAccess.ViewOnly), link.callsOf(DeviceMethods.CreatePairing.type).single().payload)
    }

    @Test
    fun `each reason for no link has its own answer`() = runTest(UnconfinedTestDispatcher()) {
        val repo = repository()
        val expected = mapOf(
            "PAIRING_NOT_AUTHORIZED" to PairingResult.NotAllowed,
            "PAIRING_UNAVAILABLE" to PairingResult.NoRoute,
            "PAIRING_PENDING_LIMIT" to PairingResult.TooManyWaiting,
            "not_implemented" to PairingResult.TooOld,
            "something_new" to PairingResult.Failed("refused"),
        )
        for ((code, result) in expected) {
            link.refuse(DeviceMethods.CreatePairing.type, code)
            assertEquals(result, repo.createPairing(), code)
        }
    }

    @Test
    fun `a name cannot hide or turn its text round`() {
        assertEquals("Studio phone", plainName("Studio\u202E\n phone\u200B"))
        assertEquals("", plainName("\u2066\u2069"))
    }
}
