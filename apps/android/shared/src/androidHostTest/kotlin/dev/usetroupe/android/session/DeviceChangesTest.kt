package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.session.ChangesRefusalKind
import dev.usetroupe.android.core.data.session.ChangesRequestResult
import dev.usetroupe.android.core.model.AuthDevice
import dev.usetroupe.android.core.model.AuthHost
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceAuthCapabilities
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.core.net.ws.ChangesRequestAuth
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DeviceChangesTest {
    private fun session(
        changes: ChangesRequestAuth,
        access: DeviceAccess = DeviceAccess.ViewOnly,
        device: String = "phone",
        hostName: String = "Studio",
    ) = AuthenticatedSession(
        host = AuthHost("host-a", hostName, "spki", 1),
        device = AuthDevice(DeviceId(device), DeviceApproval.Approved, access),
        capabilities = DeviceAuthCapabilities(write = access == DeviceAccess.FullControl, hostLocal = false),
        historyMode = null,
        runtimePolicy = null,
        routes = emptyList(),
        changes = changes,
    )

    private val mayAsk = ChangesRequestAuth(requested = false, canRequest = true, code = null)
    private val open = ChangesRequestAuth(requested = true, canRequest = false, code = null)

    @Test
    fun aPairedViewOnlyDeviceHasNothingToAsk() {
        val noted = DeviceChanges().noteAuthenticated(session(ChangesRequestAuth.None))
        assertEquals(ChangesStatus.None, noted.status)
        assertEquals("Studio", noted.hostName)
    }

    @Test
    fun aRePairedDeviceDoesNotInheritTheOldCode() {
        val held = DeviceChanges().noteAuthenticated(session(open.copy(code = "482913")))
        val repaired = held.noteAuthenticated(session(open, device = "phone-2"))
        assertEquals(ChangesStatus.Asking, repaired.status)
        assertTrue(repaired.awaitsAnswer)
    }

    @Test
    fun anotherDevicesFullControlIsNotAnApproval() {
        val held = DeviceChanges().noteAuthenticated(session(open.copy(code = "482913")))
        val other = held.noteAuthenticated(session(ChangesRequestAuth.None, DeviceAccess.FullControl, device = "phone-2"))
        assertEquals(ChangesStatus.None, other.status)
    }

    @Test
    fun aRefusalThatMayLiftOutlastsTheNextSignIn() {
        val refused = DeviceChanges().noteAuthenticated(session(mayAsk)).beginAsk()
            .applyResult(ChangesRequestResult.Refused(ChangesRefusalKind.Denied))
        assertEquals(ChangesStatus.Refused(ChangesRefusalKind.Denied), refused.noteAuthenticated(session(mayAsk)).status)

        val switchedOff = DeviceChanges().noteAuthenticated(session(mayAsk)).beginAsk()
            .applyResult(ChangesRequestResult.Refused(ChangesRefusalKind.HostViewOnly))
        assertEquals("the switch may have been turned back on", ChangesStatus.Available, switchedOff.noteAuthenticated(session(mayAsk)).status)
    }

    @Test
    fun aLateAnswerAfterTheRequestClosedChangesNothing() {
        val available = DeviceChanges().noteAuthenticated(session(mayAsk))
        assertEquals(available, available.applyResult(ChangesRequestResult.Requested("482913")))
    }

    @Test
    fun theHostNameFallsBackToTheLastOneSeen() {
        val named = DeviceChanges().noteAuthenticated(session(mayAsk))
        assertEquals("Studio", named.noteAuthenticated(session(mayAsk, hostName = "")).hostName)
    }

    @Test
    fun theCodeStaysOutOfTheStatesText() {
        val requested = DeviceChanges().noteAuthenticated(session(open.copy(code = "482913")))
        assertFalse("482913" in requested.toString())
        assertEquals("482913", requested.toUi().code)
    }
}
