package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.push.RejectOutcome
import dev.usetroupe.android.core.data.push.rejectRequest
import dev.usetroupe.android.core.data.push.requestTitle
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.fakes.FakeComputers
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

class ManagerHostLinkTest {
    /** The computer is removed while the phone looks into one of its chats. */
    @Test
    fun aLookIntoAComputerWithoutAConnectionEnds() = runTest {
        val manager = FakeComputers(this, HOST_A).manager
        val link = ManagerHostLink(manager, HOST_A)
        try {
            assertEquals(null, link.requestTitle(SessionId("c1"), "req-1"))
            assertEquals(RejectOutcome.NotSent, link.rejectRequest(SessionId("c1"), "req-1", CommandId("cmd-1")))
        } finally {
            manager.close()
        }
    }
}
