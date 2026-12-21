package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.session.ChangesRefusalKind
import dev.usetroupe.android.core.data.session.ChangesRequestResult
import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.model.AuthDevice
import dev.usetroupe.android.core.model.AuthHost
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceAuthCapabilities
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.core.net.ws.ChangesRequestAuth
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.feature.hosts.ChangesRefusal
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class DeviceChangesStoreTest {
    private val states = MutableStateFlow<Map<String, HostSessionState>>(emptyMap())
    private val answers = mutableListOf<CompletableDeferred<ChangesRequestResult>>()

    private fun TestScope.store(): DeviceChangesStore {
        val store = DeviceChangesStore(
            states = states,
            request = { CompletableDeferred<ChangesRequestResult>().also { answers += it }.await() },
            scope = backgroundScope,
        )
        runCurrent()
        return store
    }

    private fun TestScope.signIn(
        access: DeviceAccess = DeviceAccess.ViewOnly,
        changes: ChangesRequestAuth = ChangesRequestAuth(requested = false, canRequest = true, code = null),
        device: String = "phone",
    ) {
        val session = AuthenticatedSession(
            host = AuthHost(HOST, "Studio", "spki", 1),
            device = AuthDevice(DeviceId(device), DeviceApproval.Approved, access),
            capabilities = DeviceAuthCapabilities(write = access == DeviceAccess.FullControl, hostLocal = false),
            historyMode = null,
            runtimePolicy = null,
            routes = emptyList(),
            changes = changes,
        )
        publish(HostStatus.Connected(session), write = access == DeviceAccess.FullControl)
    }

    private fun TestScope.publish(status: HostStatus, write: Boolean = false) {
        states.value = mapOf(HOST to HostSessionState(HOST, status, route = null, write = write, approvalCode = null))
        runCurrent()
    }

    private fun TestScope.answer(result: ChangesRequestResult) {
        answers.last().complete(result)
        runCurrent()
    }

    private fun DeviceChangesStore.shown(): DeviceChangesBannerUi? = banners.value[HOST]

    @Test
    fun aViewOnlyPhoneIsOfferedTheAskAndNamesTheComputer() = runTest {
        val store = store()
        signIn()
        assertEquals(DeviceChangesBannerUi(ChangesRequestStatus.Available, hostName = "Studio"), store.shown())
        assertTrue(store.shown()!!.canAsk)
        assertTrue("nothing is sent before the tap", answers.isEmpty())
    }

    @Test
    fun aSecondAskWhileAskingSendsNothingMore() = runTest {
        val store = store()
        signIn()
        store.ask(HOST)
        store.ask(HOST)
        runCurrent()
        assertEquals(ChangesRequestStatus.Asking, store.shown()!!.status)
        assertFalse(store.shown()!!.canAsk)
        assertEquals(1, answers.size)

        answer(ChangesRequestResult.Requested("482913"))
        assertEquals(DeviceChangesBannerUi(ChangesRequestStatus.Requested, code = "482913", hostName = "Studio"), store.shown())
        store.ask(HOST)
        runCurrent()
        assertEquals("an open request is not asked again", 1, answers.size)
    }

    @Test
    fun aRefusalSaysWhyAndOnlyTheViewOnlySwitchesTakeTheAskAway() = runTest {
        val store = store()
        signIn()
        store.ask(HOST)
        runCurrent()
        answer(ChangesRequestResult.Refused(ChangesRefusalKind.TooSoon))
        assertEquals(ChangesRefusal.TooSoon, store.shown()!!.refusal)
        assertTrue(store.shown()!!.canAsk)

        store.ask(HOST)
        runCurrent()
        answer(ChangesRequestResult.Refused(ChangesRefusalKind.HostViewOnly))
        assertEquals(ChangesRequestStatus.Refused, store.shown()!!.status)
        assertFalse(store.shown()!!.canAsk)
        store.ask(HOST)
        runCurrent()
        assertEquals(2, answers.size)
    }

    @Test
    fun theOwnersApprovalArrivesAsAFullControlSignInAndShowsOnce() = runTest {
        val store = store()
        signIn()
        store.ask(HOST)
        runCurrent()
        answer(ChangesRequestResult.Requested("482913"))

        publish(HostStatus.Reconnecting(0, DisconnectReason.AccessChanged))
        signIn(access = DeviceAccess.FullControl, changes = ChangesRequestAuth.None)
        assertEquals(DeviceChangesBannerUi(ChangesRequestStatus.Approved, hostName = "Studio"), store.shown())

        store.acknowledgeApproved(HOST)
        store.acknowledgeApproved(HOST)
        runCurrent()
        assertNull(store.shown())
    }

    @Test
    fun aFullControlPhoneShowsNothing() = runTest {
        val store = store()
        signIn(access = DeviceAccess.FullControl, changes = ChangesRequestAuth.None)
        assertNull(store.shown())
    }

    @Test
    fun aReconnectKeepsTheRequestedCodeWhileTheHostIsAskedAgain() = runTest {
        val store = store()
        signIn(changes = ChangesRequestAuth(requested = true, canRequest = false, code = "482913"))
        assertEquals("482913", store.shown()!!.code)
        assertTrue("a sign-in that carries the code needs no request", answers.isEmpty())

        publish(HostStatus.Reconnecting(0, DisconnectReason.Silent))
        assertEquals("482913", store.shown()!!.code)

        signIn(changes = ChangesRequestAuth(requested = true, canRequest = false, code = null))
        assertEquals(DeviceChangesBannerUi(ChangesRequestStatus.Requested, code = "482913", hostName = "Studio"), store.shown())
        assertEquals("the shown code is checked again once", 1, answers.size)

        answer(ChangesRequestResult.Refused(ChangesRefusalKind.Failed))
        assertEquals("a failed re-check keeps the code", "482913", store.shown()!!.code)
    }

    @Test
    fun aRenewedCodeReplacesTheShownOne() = runTest {
        val store = store()
        signIn(changes = ChangesRequestAuth(requested = true, canRequest = false, code = "482913"))
        signIn(changes = ChangesRequestAuth(requested = true, canRequest = false, code = null))
        answer(ChangesRequestResult.Requested("731005"))
        assertEquals("731005", store.shown()!!.code)
    }

    @Test
    fun anOpenRequestWithNoCodeOnThisPhoneFetchesItOnce() = runTest {
        val store = store()
        val open = ChangesRequestAuth(requested = true, canRequest = false, code = null)
        signIn(changes = open)
        assertEquals(ChangesRequestStatus.Asking, store.shown()!!.status)
        signIn(changes = open)
        assertEquals("a sign-in while asking sends nothing more", 1, answers.size)

        answer(ChangesRequestResult.Requested("482913"))
        assertEquals("482913", store.shown()!!.code)
    }

    @Test
    fun theSameSignInRepublishedIsNotNoticedAgain() = runTest {
        val store = store()
        signIn(changes = ChangesRequestAuth(requested = true, canRequest = false, code = "482913"))
        signIn(changes = ChangesRequestAuth(requested = true, canRequest = false, code = null))
        answer(ChangesRequestResult.Requested("482913"))
        val connected = states.value.getValue(HOST)
        states.value = mapOf(HOST to connected.copy(write = true))
        runCurrent()
        assertEquals("the same session object is the same sign-in", 1, answers.size)
    }

    @Test
    fun aDeclinedRequestOffersTheAskAgainAfterTheNextSignIn() = runTest {
        val store = store()
        signIn(changes = ChangesRequestAuth(requested = true, canRequest = false, code = "482913"))
        signIn()
        assertEquals(DeviceChangesBannerUi(ChangesRequestStatus.Available, hostName = "Studio"), store.shown())
    }

    @Test
    fun aRemovedHostLeavesNothingBehind() = runTest {
        val store = store()
        signIn()
        states.value = emptyMap()
        runCurrent()
        assertNull(store.shown())
    }

    @Test
    fun theCodeStaysOutOfTheCardsText() {
        val ui = DeviceChangesBannerUi(ChangesRequestStatus.Requested, code = "482913", hostName = "Studio")
        assertFalse("482913" in ui.toString())
    }

    private companion object {
        const val HOST = "host-a"
    }
}
