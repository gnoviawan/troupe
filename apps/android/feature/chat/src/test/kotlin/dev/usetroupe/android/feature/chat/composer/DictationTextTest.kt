package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.model.AvailableCommand
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class DictationTextTest {
    @Test
    fun wordsJoinWithOneSpaceAndPunctuationStaysOnItsWord() {
        assertEquals("satu dua", joinWords("satu ", " dua"))
        assertEquals("satu, dua", joinWords("satu", ", dua"))
        assertEquals("dua", joinWords("", "dua"))
        assertEquals("satu", joinWords("satu", " "))
    }

    @Test
    fun aShortSettledWordSaidAgainIsNotTakenForARepeat() {
        assertEquals("tes build", newInPartial(listOf("Tes."), "tes build"))
        assertEquals("build", newInResult(listOf("Tes."), "tes build"))
        assertEquals("", newInResult(listOf("Satu.", "Dua."), "dua"))
        assertEquals("tiga", newInResult(listOf("Satu.", "Dua."), "tiga"))
    }

    @Test
    fun theVocabularyIsTheProjectTheFilesTheCommandsAndTheAgents() {
        val state = PickerFakes.idle.copy(
            draft = ComposerDraft().pick(0, 0, FileMention("src/ui/Footer.kt", "/w/src/ui/Footer.kt").token),
            assist = ComposerAssist(projectName = "troupe-web", commands = listOf(AvailableCommand("compact"))),
        )
        assertEquals(listOf("troupe-web", "Footer.kt", "compact", state.picker.agentName), state.dictationVocabulary().take(4))
    }

    @Test
    fun theVocabularyHasNoBlankRepeatedOrUninstalledNamesAndIsShort() {
        fun words(vararg commands: String) = PickerFakes.idle.copy(
            assist = ComposerAssist(projectName = " ", commands = commands.map { AvailableCommand(it) }),
        ).dictationVocabulary()

        val words = words("compact", " compact ", "", "review")
        assertEquals(listOf("compact", "review"), words.take(2))
        assertEquals(words.distinct(), words)
        val agents = PickerFakes.idle.picker.agents.groupBy({ it.group == AgentGroup.Ready }, { it.name })
        assertTrue(words.containsAll(agents.getValue(true)))
        assertEquals(emptyList<String>(), words.filter { it in agents.getValue(false) })
        assertEquals(100, words(*Array(150) { "command-$it" }).size)
    }
}
