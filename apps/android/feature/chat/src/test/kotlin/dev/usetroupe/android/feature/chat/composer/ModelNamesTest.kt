package dev.usetroupe.android.feature.chat.composer

import org.junit.Assert.assertEquals
import org.junit.Test

class ModelNamesTest {
    private val levels = listOf("Low", "Medium", "High", "Extra High", "Max")

    /** Each of [names] has [own] levels. */
    private fun drawn(names: List<String>, own: List<String>) = drawnModelNames(names, names.map { own })

    @Test
    fun aLevelOfAnotherModelIsAPartOfTheName() {
        val names = listOf("Kimi K3 Max", "Qwen3.7 Max", "Qwen3.8 Max")
        assertEquals(listOf("Kimi K3", "Qwen3.7 Max", "Qwen3.8 Max"), drawnModelNames(names, listOf(levels, emptyList(), listOf("Low", "High"))))
    }

    @Test
    fun anEffortAtTheEndOfAModelsNameIsNotDrawn() {
        val names = listOf(
            "SWE-2.1 Medium", "SWE-2 High", "SWE-2 Flash Medium", "GLM-5.2 High", "GLM-5.2 High 1M", "SWE-2 Medium Priority",
            "Fusion (Opus High + SWE-2 Medium)", "GPT-5.6 extra high", "Claude Opus 5.6",
        )
        assertEquals(
            listOf(
                "SWE-2.1", "SWE-2", "SWE-2 Flash", "GLM-5.2", "GLM-5.2 High 1M", "SWE-2 Medium Priority",
                "Fusion (Opus High + SWE-2 Medium)", "GPT-5.6", "Claude Opus 5.6",
            ),
            drawn(names, levels),
        )
    }

    @Test
    fun twoModelsNeverGetTheSameName() {
        val both = listOf("Composer Low", "Composer High", "Grok", "Grok Max")
        assertEquals(both, drawn(both, levels))
        assertEquals(listOf("Grok", "Kimi"), drawn(listOf("Grok", "Kimi High"), levels))
    }

    @Test
    fun anAgentWithoutEffortsKeepsItsNames() {
        assertEquals(listOf("Auto High", "High"), drawn(listOf("Auto High", "High"), emptyList()))
        assertEquals("a name that is only that word", listOf("High"), drawn(listOf("High"), levels))
    }

    @Test
    fun aScreenReaderHearsTheWholeName() {
        val picker = PickerFakes.Settings.devin.copy(
            label = "GLM-5.2",
            models = ModelListState.Loaded(listOf(ModelChoice("glm", "GLM-5.2 High", drawn = "GLM-5.2")), "glm"),
        )
        assertEquals("GLM-5.2 High. ${picker.effortLabel}. ${picker.agentName}", pillDescription(picker))
    }
}
