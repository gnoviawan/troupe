package dev.usetroupe.android.feature.chat.work

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createComposeRule
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * The work clock ticks every second while a turn runs. Only the rows that read the work
 * environment may recompose on a tick; the transcript and composer under [ChatWorkScreen] must not.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class WorkEnvironmentRecompositionTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun aClockTickRecomposesOnlyTheRowsThatReadTheEnvironment() {
        var state by mutableStateOf(ChatWorkUiState(nowMs = 1_000, canOpenFiles = false))
        val bystander = CompositionCounter()
        val reader = CompositionCounter()
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                ChatWorkScreen(state, onEvent = {}) {
                    Bystander(bystander)
                    EnvironmentReader(reader)
                }
            }
        }
        composeRule.waitForIdle()
        val bystanderBefore = bystander.count
        val readerBefore = reader.count
        assertTrue(bystanderBefore > 0)

        state = state.copy(nowMs = 2_000)
        composeRule.waitForIdle()

        assertEquals(bystanderBefore, bystander.count)
        assertEquals(readerBefore + 1, reader.count)
    }
}

/** Counts how often a composable body runs. One instance per composable, so skipping compares it by identity. */
private class CompositionCounter {
    var count = 0
}

@Composable
private fun Bystander(counter: CompositionCounter) {
    counter.count++
    Text("transcript")
}

@Composable
private fun EnvironmentReader(counter: CompositionCounter) {
    counter.count++
    Text("${LocalWorkEnvironment.current.nowMs}")
}
