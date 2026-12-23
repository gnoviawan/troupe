package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.model.AvailableCommand
import org.junit.Assert.assertEquals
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
            draft = ComposerDraft(mentions = listOf(FileMention("src/ui/Footer.kt", "/w/src/ui/Footer.kt"))),
            assist = ComposerAssist(projectName = "troupe-web", commands = listOf(AvailableCommand("compact"))),
        )
        assertEquals(listOf("troupe-web", "Footer.kt", "compact", state.picker.agentName), state.dictationVocabulary().take(4))
    }
}
