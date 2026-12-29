package dev.usetroupe.android.bench

import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.MainDispatcherRule
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class BenchHomeTest {
    @get:Rule
    val main = MainDispatcherRule()

    /** A banner there is drawn in every frame of the slides that the perf runs measure. */
    @Test
    fun homeOfTheBenchmarkShowsNoBanner() = runTest(main.dispatcher) {
        val sessions = BenchGraph().sessions
        val launcher = LauncherViewModel(sessions, compute = main.dispatcher)
        backgroundScope.launch { launcher.state.collect {} }
        launcher.open("bench-project")
        runCurrent()

        assertTrue("the computer has said which agents it has", checkNotNull(sessions.workspace.value).agentsLoaded.value)
        assertEquals("troupe-web", launcher.state.value.projectName)
        assertNull(launcher.state.value.banner)
    }
}
