package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.DevicesRequestChangesReply
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ChangesRequestTest {
    private fun refusedWith(code: String): ChangesRequestResult =
        ChangesRequestResult.of(WsResult.Err(WsError(WsErrorCode(code), "refused")))

    @Test
    fun everyHostRefusalMapsToTheReasonTheCardExplains() {
        assertEquals(ChangesRequestResult.Refused(ChangesRefusalKind.Denied), refusedWith("DEVICE_CHANGES_DENIED"))
        assertEquals(ChangesRequestResult.Refused(ChangesRefusalKind.TooSoon), refusedWith("DEVICE_CHANGES_TOO_SOON"))
        assertEquals(ChangesRequestResult.Refused(ChangesRefusalKind.HostViewOnly), refusedWith("DEVICE_CHANGES_HOST_VIEW_ONLY"))
        assertEquals(ChangesRequestResult.Refused(ChangesRefusalKind.AdminViewOnly), refusedWith("REMOTE_POLICY_VIEW_ONLY"))
        assertEquals(ChangesRequestResult.Refused(ChangesRefusalKind.Busy), refusedWith("PAIRING_PENDING_LIMIT"))
        for (other in listOf(
            "DEVICE_CHANGES_NOT_ALLOWED",
            "DEVICE_NOT_FOUND",
            "DEVICE_REVOKED",
            "AUTH_UNAVAILABLE",
            "unsupported",
        )) {
            assertEquals(ChangesRequestResult.Refused(ChangesRefusalKind.Failed), refusedWith(other), other)
        }
    }

    @Test
    fun noAnswerIsAFailedAsk() {
        for (failure in RequestFailure.entries) {
            assertEquals(ChangesRequestResult.Refused(ChangesRefusalKind.Failed), ChangesRequestResult.of(WsResult.Failed(failure)))
        }
    }

    @Test
    fun onlyTheViewOnlySwitchesRuleOutAskingAgain() {
        assertEquals(
            setOf(ChangesRefusalKind.HostViewOnly, ChangesRefusalKind.AdminViewOnly),
            ChangesRefusalKind.entries.filterNot { it.canAskAgain }.toSet(),
        )
    }

    @Test
    fun anAnswerCarriesTheCodeButNotInItsText() {
        val result = ChangesRequestResult.of(WsResult.Ok(DevicesRequestChangesReply(DeviceId("d"), "482913")))
        assertEquals(ChangesRequestResult.Requested("482913"), result)
        assertFalse("482913" in result.toString())
        assertTrue("redacted" in result.toString())
    }
}
