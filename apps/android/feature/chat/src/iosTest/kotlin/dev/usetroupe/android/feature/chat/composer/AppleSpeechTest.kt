package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.feature.chat.composer.SpeechPace.Next
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import platform.Foundation.NSURLErrorDomain

class AppleSpeechTest {
    @Test
    fun aPauseAsksForTheRestOnceAndGivesUpOnIt() {
        val pace = SpeechPace(longest = Long.MAX_VALUE)
        pace.heard(1_000)
        pace.heard(2_000)
        assertEquals(Next.Listen, pace.next(3_499))
        assertEquals(Next.AskForTheRest, pace.next(3_500))
        assertEquals(Next.Listen, pace.next(5_499))
        assertEquals(Next.Over, pace.next(5_500))
    }

    @Test
    fun silenceEndsASessionOnlyBeforeTheFirstWord() {
        assertEquals(Next.Listen, SpeechPace(Long.MAX_VALUE).next(5_999))
        assertEquals(Next.Silence, SpeechPace(Long.MAX_VALUE).next(6_000))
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
    }

    @Test
    fun aLanguageOfThePhoneAsARecognizerNamesIt() {
        assertEquals("zh-CN", speechTag("zh-Hans-CN"))
        assertEquals("id-ID", speechTag("id-ID"))
        assertEquals("id", speechTag("id"))
        assertNull(speechTag("emoji"))
    }

    @Test
    fun indonesianIsRecognized() {
        var known: SpeechSupport? = null
        AppleSpeechEngine().support { known = it }
        assertEquals("id-ID", known.tagFor("id"))
        assertEquals("en-ID", known.tagFor("en-ID"), "iOS knows English of many places")
    }
}
