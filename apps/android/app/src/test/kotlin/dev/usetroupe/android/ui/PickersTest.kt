package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.model.ConfigOptionCategory
import dev.usetroupe.android.core.model.ConfigSelectEntry
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionModel
import dev.usetroupe.android.core.model.SessionModelState
import dev.usetroupe.android.feature.chat.composer.ModelListState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PickersTest {
    private fun effort(vararg levels: String) = listOf(
        SessionConfigOption(
            id = "effort",
            name = "Effort",
            category = ConfigOptionCategory.ThoughtLevel,
            type = SessionConfigOption.TYPE_SELECT,
            currentValue = JsonPrimitive(levels.first().lowercase()),
            options = levels.map { ConfigSelectEntry.Option(it.lowercase(), it) },
        ),
    )

    /** The names are those OpenCode gave on 2026-12-28, but for the provider's; the last two are Devin's. */
    private val names = listOf("Cloud / Kimi K3", "Cloud / Qwen3.7 Max", "Cloud / Qwen3.7 Plus", "Cloud / Qwen3.8 Flash", "Cloud / Qwen3.8 Max", "SWE-2 High", "SWE-2 Max Preview")
    private val controls = SessionControls(models = SessionModelState(names[0], names.map { SessionModel(it, it) }), configOptions = effort("Low", "Medium", "High", "Default"))
    private val catalog = AgentCatalog()
        .learned("Cloud / Qwen3.7 Max", emptyList(), at = 1)
        .learned("Cloud / Qwen3.8 Max", effort("Low", "High"), at = 2)
        .learned("SWE-2 High", effort("Low", "High", "Max"), at = 3)
    private val source = PickerSource("fake", "Fake", controls, entries = emptyList(), catalog = catalog)

    @Test
    fun aWordThatIsALevelOfAnotherModelStaysInTheName() {
        val rows = (ChatMapping.picker(source).models as ModelListState.Loaded).models
        assertEquals(names.map { if (it == "SWE-2 High") "SWE-2" else it }, rows.map { it.drawn })
    }

    @Test
    fun aPickerIsMadeOnceForWhatItIsMadeOfAndNotOnTheCallersThread() = runTest(UnconfinedTestDispatcher()) {
        var made = 0
        val pickers = Pickers(StandardTestDispatcher(testScheduler)) { made++; ChatMapping.picker(it) }
        val first = async { pickers.of(source) }
        assertEquals("not before the other thread comes to it", 0, made)
        runCurrent()
        assertEquals("Cloud / Kimi K3", first.await().label)

        val again = async { pickers.of(source.copy(controls = controls.copy())) }
        assertTrue("at once", again.isCompleted)
        assertEquals(1, made)

        val news = async { pickers.of(source.copy(catalog = catalog.learned("Cloud / Qwen3.7 Plus", effort("Low", "Plus"), at = 4))) }
        runCurrent()
        assertEquals("Cloud / Qwen3.7", (news.await().models as ModelListState.Loaded).models[2].drawn)
        assertEquals(2, made)
    }
}
