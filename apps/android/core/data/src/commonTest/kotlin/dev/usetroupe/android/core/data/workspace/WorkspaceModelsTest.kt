package dev.usetroupe.android.core.data.workspace

import kotlin.test.Test
import kotlin.test.assertEquals

class WorkspaceModelsTest {
    @Test
    fun aComputerIsTooOldWhenItDoesNotKnowTheRouteOrTheRequest() {
        val answers = listOf("HTTP_INVOKE_ROUTE_REFUSED", "not_implemented", "unsupported", "UNREACHABLE", "READ_ONLY", "HTTP_404")
        assertEquals(
            listOf("HTTP_INVOKE_ROUTE_REFUSED", "not_implemented"),
            answers.filter { WorkspaceResult.Failed(it, "").isTooOld() },
        )
    }
}
