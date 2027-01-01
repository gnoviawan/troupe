package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.feature.chat.composer.SpeechPace.Next
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import platform.Foundation.NSURLErrorDomain

class AppleSpeechTest {
    @Test
    fun aPauseAsksForTheRestOnceAndGivesUpOnIt() {
        val pace = SpeechPace()
        pace.heard(1_000)
        pace.heard(2_000)
        assertEquals(Next.Listen, pace.next(3_499))
        assertEquals(Next.AskForTheRest, pace.next(3_500))
        assertEquals(Next.Listen, pace.next(5_499))
        assertEquals(Next.Over, pace.next(5_500))
    }

    /** Whoever began to speak a moment before has not been answered yet. */
    @Test
    fun nobodySpokeOnlyWhenNothingComesBack() {
        val quiet = SpeechPace()
        assertEquals(listOf(Next.Listen, Next.AskForTheRest, Next.Listen, Next.Silence), listOf(5_999L, 6_000, 7_999, 8_000).map(quiet::next))

        val late = SpeechPace()
        assertEquals(Next.AskForTheRest, late.next(6_000))
        late.heard(7_500)
        assertEquals(listOf(Next.Listen, Next.Over), listOf(9_499L, 9_500).map(late::next), "words still come")
    }

    @Test
    fun aSlowLineHasMoreTime() {
        val pace = SpeechPace(longest = 50_000, answer = SpeechPace.ONLINE_ANSWER_MS)
        assertEquals(listOf(Next.AskForTheRest, Next.Listen, Next.Silence), listOf(6_000L, 10_999, 11_000).map(pace::next))
    }

    @Test
    fun whoeverTalksOnIsCutBeforeTheServiceDoesIt() {
        val pace = SpeechPace(longest = 50_000)
        pace.heard(49_900)
        assertEquals(Next.AskForTheRest, pace.next(50_000))
    }

    @Test
    fun aTextThatBeginsAgainIsANewSentence() {
        assertTrue(startsAnew("add a dark mode to settings", "then"))
        assertFalse(startsAnew("add a dark mode to settings", "add a dark mode"))
        assertFalse(startsAnew("I dark mode to settings", "Add a dark mode to settings"))
        assertFalse(startsAnew("add", "then"))
        assertFalse(startsAnew("add a dark mode to settings", ""))
    }

    /** iOS says them as one text, in parts and as the last one. */
    @Test
    fun aNewSentenceDoesNotTakeThePlaceOfTheOneBefore() {
        val text = SpeechText()
        val said = listOf("add a dark", "add a dark mode to settings", "then", "then test it").map(text::next)
        assertEquals(listOf(null, null, SpeechEvent.Segment("add a dark mode to settings"), null), said)
        assertEquals("then test it", text.heard)
    }

    @Test
    fun whatIosSaysOfAFailure() {
        assertEquals(SpeechError.Network, speechError(NSURLErrorDomain, -1009))
        assertEquals(SpeechError.Silence, speechError("kAFAssistantErrorDomain", 1110))
        assertEquals(SpeechError.Other, speechError("SFSpeechErrorDomain", 2))
    }

    @Test
    fun aVoiceMovesTheWaveformAndAQuietRoomDoesNot() {
        assertEquals(1f, voiceLevel(rmsAsAndroid(-14f)))
        assertEquals(0.5f, voiceLevel(rmsAsAndroid(-32f)))
        assertEquals(0.08f, voiceLevel(rmsAsAndroid(-120f)))
        assertEquals(listOf(true, false), listOf(-14f, -50f).map(::isVoice))
    }

    @Test
    fun aLanguageOfThePhoneAsARecognizerNamesIt() {
        assertEquals("zh-CN", speechTag("zh-Hans-CN"))
        assertEquals("id-ID", speechTag("id-ID"))
        assertEquals("id", speechTag("id"))
    }

    @Test
    fun indonesianIsRecognized() {
        var known: SpeechSupport? = null
        AppleSpeechEngine().support { known = it }
        assertEquals("id-ID", known.tagFor("id"))
        assertEquals("en-ID", known.tagFor("en-ID"), "iOS knows English of many places")
    }
}
