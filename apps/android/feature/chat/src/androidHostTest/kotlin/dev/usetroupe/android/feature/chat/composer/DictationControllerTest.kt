package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.session.InMemoryDictationSettings
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Dictation against a recognizer the test plays: what it is asked for, and what the row then shows. */
@OptIn(ExperimentalCoroutinesApi::class)
class DictationControllerTest {
    private class FakeEngine(
        var support: SpeechSupport?,
        override val canMix: Boolean = true,
        override val canDownload: Boolean = true,
    ) : SpeechEngine {
        val asked = mutableListOf<SpeechRequest>()
        val sessions = mutableListOf<(SpeechEvent) -> Unit>()
        val downloads = mutableListOf<Pair<String, (DownloadState) -> Unit>>()
        var open = false
        override var hasMore = false

        override fun start(request: SpeechRequest, onEvent: (SpeechEvent) -> Unit) {
            asked += request
            sessions += onEvent
            open = true
        }

        override fun stop() {
            open = false
        }

        override fun support(onResult: (SpeechSupport?) -> Unit) = onResult(support)

        override fun download(language: String, onState: (DownloadState) -> Unit) {
            downloads += language to onState
        }

        override fun release() = stop()

        fun send(event: SpeechEvent) = sessions.last()(event)
    }

    private class FakeMicrophone(override var granted: Boolean) : Microphone {
        var askedAgain = 0
        override fun ask() = Unit
        override fun askAgain() {
            askedAgain++
        }
    }

    private object AllowedMicrophone : Microphone {
        override val granted = true
        override fun ask() = Unit
        override fun askAgain() = Unit
    }

    private val indonesianPhone = PhoneLanguages(listOf("id-ID", "en-US"), keyboard = "en-US")
    private val englishPhone = PhoneLanguages(listOf("en-US"), keyboard = "en-US")

    private fun TestScope.dictation(
        engine: FakeEngine,
        phone: PhoneLanguages = indonesianPhone,
        settings: InMemoryDictationSettings = InMemoryDictationSettings(),
        microphone: Microphone = AllowedMicrophone,
    ) = DictationController(engine, microphone, settings, { phone }, backgroundScope, { testScheduler.currentTime })

    private val DictationController.row get() = phase as VoicePhase.Listening

    private fun TestScope.started(engine: FakeEngine, phone: PhoneLanguages = indonesianPhone): DictationController =
        dictation(engine, phone).also {
            it.start()
            runCurrent()
        }

    @Test
    fun anIndonesianPhoneAsksForIndonesian() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        assertEquals("id-ID", engine.asked.single().language)
        assertEquals("id-ID", voice.languages.current)
    }

    @Test
    fun anEnglishPhoneAsksForIndonesianOnceItIsPickedAndRemembersIt() = runTest {
        val settings = InMemoryDictationSettings()
        val engine = FakeEngine(support = null)
        val voice = dictation(engine, englishPhone, settings)
        voice.start()
        runCurrent()
        assertEquals("en-US", engine.asked.single().language)
        voice.pick("id-ID")
        runCurrent()
        assertEquals(listOf("en-US", "id-ID"), engine.asked.map { it.language })
        assertEquals("id-ID", settings.language.value)

        val later = FakeEngine(support = null)
        dictation(later, englishPhone, settings).start()
        runCurrent()
        assertEquals("id-ID", later.asked.single().language)
    }

    @Test
    fun aRecognizerThatListsNothingLeavesAndroidsLanguagesToPickFrom() = runTest {
        val phone = englishPhone.copy(offered = listOf("en-US", "id-ID", "jv-ID"))
        assertEquals(listOf("id-ID", "jv-ID"), started(FakeEngine(support = null), phone).languages.others)
        val reported = SpeechSupport(online = setOf("en-US", "id-ID"))
        assertEquals(listOf("id-ID"), started(FakeEngine(reported), phone).languages.others)
    }

    @Test
    fun changingTheLanguageKeepsTheWordsAndIgnoresTheOldSession() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine, englishPhone)
        engine.send(SpeechEvent.Partial("open the settings"))
        val old = engine.sessions.last()
        voice.pick("id-ID")
        runCurrent()
        old(SpeechEvent.Result("open the settings"))
        engine.send(SpeechEvent.Partial("lalu jalankan tes"))
        assertEquals("open the settings lalu jalankan tes", voice.row.words)
        assertEquals("open the settings", voice.row.text)
    }

    @Test
    fun listeningGoesOnAcrossPausesAndJoinsTheSegments() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Partial("perbaiki"))
        engine.send(SpeechEvent.Result("Perbaiki footer"))
        runCurrent()
        advanceTimeBy(5_000)
        engine.send(SpeechEvent.Failed(SpeechError.Silence))
        runCurrent()
        engine.send(SpeechEvent.Partial("lalu jalankan"))
        engine.send(SpeechEvent.Result("lalu jalankan tesnya"))
        runCurrent()
        assertEquals(4, engine.asked.size)
        assertNull(voice.row.problem)
        assertEquals("Perbaiki footer lalu jalankan tesnya", voice.use())
        assertEquals(VoicePhase.Idle, voice.phase)
        assertFalse(engine.open)
    }

    @Test
    fun aSegmentedSessionNeitherLosesNorRepeatsWords() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Partial("buka file composer"))
        engine.send(SpeechEvent.Segment("Buka file composer."))
        // Some recognizers send the whole session again in each partial and in the result.
        engine.send(SpeechEvent.Partial("buka file composer ganti warnanya"))
        assertEquals("Buka file composer. ganti warnanya", voice.row.words)
        engine.send(SpeechEvent.Segment("Ganti warnanya."))
        engine.send(SpeechEvent.Result("Buka file composer. Ganti warnanya."))
        runCurrent()
        assertEquals("Buka file composer. Ganti warnanya.", voice.row.words)
        engine.send(SpeechEvent.Partial("sekarang"))
        engine.send(SpeechEvent.SessionEnd)
        runCurrent()
        assertEquals("Buka file composer. Ganti warnanya. sekarang", voice.use())
    }

    @Test
    fun useBeforeTheRecognizerSettlesTakesThePartialWords() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Partial("cek log server"))
        assertEquals("cek log server", voice.use())
    }

    @Test
    fun silenceWithNoWordsSaysSoAndTryAgainListensAgain() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        repeat(2) {
            advanceTimeBy(5_000)
            engine.send(SpeechEvent.Failed(SpeechError.Silence))
            runCurrent()
        }
        assertEquals(VoiceProblem.NoSpeech, voice.row.problem)
        assertFalse(engine.open)
        voice.retry()
        runCurrent()
        assertNull(voice.row.problem)
        assertTrue(engine.open)
    }

    @Test
    fun wordsBegunWhileTheLastSilentSessionEndedGetOneMore() = runTest {
        val engine = FakeEngine(support = null)
        fun TestScope.silence() {
            advanceTimeBy(5_000)
            engine.send(SpeechEvent.Failed(SpeechError.Silence))
            runCurrent()
        }
        val voice = started(engine)
        silence()
        engine.hasMore = true
        silence()
        assertNull(voice.row.problem)
        assertEquals(3, engine.asked.size)
        engine.send(SpeechEvent.Result("halo"))
        runCurrent()
        assertEquals("halo", voice.row.words)
        voice.cancel()

        engine.hasMore = false
        voice.start()
        runCurrent()
        silence()
        engine.hasMore = true
        repeat(2) { silence() }
        assertEquals("a loud room is no voice", VoiceProblem.NoSpeech, voice.row.problem)
    }

    @Test
    fun aLongPauseAfterWordsKeepsListening() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Result("satu"))
        runCurrent()
        repeat(6) {
            advanceTimeBy(5_000)
            engine.send(SpeechEvent.Failed(SpeechError.Silence))
            runCurrent()
        }
        assertNull(voice.row.problem)
        assertTrue(engine.open)
        assertEquals("satu", voice.row.words)
    }

    @Test
    fun twoMinutesWithoutAWordTurnTheMicrophoneOffAndKeepTheWords() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Result("satu"))
        runCurrent()
        repeat(12) {
            assertNull(voice.row.problem)
            advanceTimeBy(10_000)
            engine.send(SpeechEvent.SessionEnd)
            runCurrent()
            voice.tick()
        }
        assertEquals(VoiceProblem.Paused, voice.row.problem)
        assertFalse(engine.open)
        assertEquals("satu", voice.use())
    }

    @Test
    fun twoMinutesOfSilenceInOneSessionTurnTheMicrophoneOffToo() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Partial("satu"))
        advanceTimeBy(119_000)
        voice.tick()
        assertNull(voice.row.problem)
        advanceTimeBy(1_000)
        voice.tick()
        assertEquals(VoiceProblem.Paused, voice.row.problem)
        assertFalse(engine.open)
        assertEquals("satu", voice.use())
    }

    @Test
    fun aRecognizerThatFailsAtOnceIsNotRestartedForever() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Result("satu"))
        repeat(3) {
            advanceTimeBy(500)
            engine.send(SpeechEvent.Failed(SpeechError.Silence))
        }
        advanceTimeBy(5_000)
        assertEquals(VoiceProblem.Stopped, voice.row.problem)
        assertEquals("satu", voice.row.words)
    }

    @Test
    fun aBusyRecognizerIsTriedAgainThenNamed() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Partial("satu dua"))
        repeat(2) {
            engine.send(SpeechEvent.Failed(SpeechError.Busy))
            advanceTimeBy(500)
            assertNull(voice.row.problem)
        }
        engine.send(SpeechEvent.Failed(SpeechError.Busy))
        assertEquals(3, engine.asked.size)
        assertEquals(VoiceProblem.Busy, voice.row.problem)
        assertEquals("satu dua", voice.row.words)
    }

    @Test
    fun noNetworkFallsBackToTheInstalledPackElseSaysSo() = runTest {
        val installed = FakeEngine(SpeechSupport(installed = setOf("id-ID")))
        val offline = started(installed)
        installed.send(SpeechEvent.Failed(SpeechError.Network))
        runCurrent()
        assertEquals(listOf(false, true), installed.asked.map { it.offline })
        assertNull(offline.row.problem)

        val online = FakeEngine(SpeechSupport(online = setOf("id-ID")))
        val stopped = started(online)
        online.send(SpeechEvent.Failed(SpeechError.Network))
        assertEquals(VoiceProblem.Offline, stopped.row.problem)
    }

    @Test
    fun aMissingLanguageOffersItsDownloadAndListensWhenItIsDone() = runTest {
        val engine = FakeEngine(SpeechSupport(installed = setOf("en-US"), downloadable = setOf("id-ID")))
        val voice = started(engine)
        engine.send(SpeechEvent.Failed(SpeechError.NotInstalled))
        assertEquals(VoiceProblem.NotInstalled, voice.row.problem)
        assertEquals("Indonesian is not on this phone yet." to ProblemAction.Download, problemCopy(VoiceProblem.NotInstalled, voice.languages))

        voice.download("id-ID")
        val (language, state) = engine.downloads.single()
        assertEquals("id-ID", language)
        state(DownloadState.Running(40))
        assertEquals("Downloading Indonesian, 40%." to null, problemCopy(VoiceProblem.NotInstalled, voice.languages))
        state(DownloadState.Done)
        runCurrent()
        assertNull(voice.row.problem)
        assertEquals(2, engine.asked.size)
    }

    private val indonesianToDownload = SpeechSupport(installed = setOf("en-US"), downloadable = setOf("id-ID"))
    private val indonesianInstalled = SpeechSupport(installed = setOf("en-US", "id-ID"))

    /** Dictation stopped on the missing pack, with its download asked for from the row. */
    private fun TestScope.downloading(engine: FakeEngine): DictationController = started(engine).also {
        engine.send(SpeechEvent.Failed(SpeechError.NotInstalled))
        it.download("id-ID")
    }

    @Test
    fun aScheduledDownloadIsLookedForAgainOnRetry() = runTest {
        val engine = FakeEngine(indonesianToDownload)
        val voice = downloading(engine)
        engine.downloads.single().second(DownloadState.Scheduled)
        engine.support = indonesianInstalled
        voice.retry()
        runCurrent()
        assertEquals(emptyList<String>(), voice.languages.downloadable)
        assertNull(voice.languages.download)
        engine.send(SpeechEvent.Failed(SpeechError.Network))
        runCurrent()
        assertTrue(engine.asked.last().offline)
    }

    @Test
    fun openingTheSheetLooksAgainAtWhatIsInstalled() = runTest {
        val engine = FakeEngine(indonesianToDownload)
        val voice = dictation(engine)
        voice.showLanguages()
        runCurrent()
        assertEquals(listOf("id-ID"), voice.languages.downloadable)
        voice.download("id-ID")
        engine.downloads.single().second(DownloadState.Scheduled)
        engine.support = indonesianInstalled
        voice.showLanguages()
        runCurrent()
        assertEquals(emptyList<String>(), voice.languages.downloadable)
        assertNull(voice.languages.download)
    }

    @Test
    fun aDownloadThatEndsAfterTheUserLeftWaitsForThem() = runTest {
        val engine = FakeEngine(indonesianToDownload)
        val voice = downloading(engine)
        voice.pause()
        engine.support = indonesianInstalled
        engine.downloads.single().second(DownloadState.Done)
        runCurrent()
        assertEquals(1, engine.asked.size)
        assertEquals("Indonesian is ready." to ProblemAction.Retry, problemCopy(voice.row.problem!!, voice.languages))
        voice.retry()
        runCurrent()
        assertEquals(2, engine.asked.size)
    }

    @Test
    fun aDownloadDoesNotRestartALaterDictation() = runTest {
        val engine = FakeEngine(indonesianToDownload)
        val voice = downloading(engine)
        voice.cancel()
        voice.start()
        runCurrent()
        engine.send(SpeechEvent.Failed(SpeechError.NotInstalled))
        engine.downloads.single().second(DownloadState.Done)
        runCurrent()
        assertEquals(VoiceProblem.NotInstalled, voice.row.problem)
        assertEquals(2, engine.asked.size)
    }

    @Test
    fun anUnsupportedLanguageAndADeadMicrophoneAreNamed() = runTest {
        for ((error, problem) in listOf(
            SpeechError.NotSupported to VoiceProblem.NotSupported,
            SpeechError.Microphone to VoiceProblem.Microphone,
        )) {
            val engine = FakeEngine(support = null)
            val voice = started(engine)
            engine.send(SpeechEvent.Failed(error))
            assertEquals(problem, voice.row.problem)
        }
    }

    @Test
    fun aRefusalAfterWordsKeepsThemAndAllowGoesOn() = runTest {
        val engine = FakeEngine(support = null)
        val microphone = FakeMicrophone(granted = true)
        val voice = dictation(engine, microphone = microphone)
        voice.start()
        runCurrent()
        engine.send(SpeechEvent.Result("satu dua"))
        runCurrent()
        engine.send(SpeechEvent.Partial("tiga"))
        engine.send(SpeechEvent.Failed(SpeechError.Permission))
        assertEquals(VoiceProblem.NotAllowed, voice.row.problem)
        assertEquals("satu dua tiga", voice.row.words)
        assertFalse(engine.open)

        microphone.granted = false
        voice.allow()
        assertEquals(1, microphone.askedAgain)
        voice.onMicrophone(granted = false)
        assertEquals("satu dua tiga", voice.row.words)
        voice.onMicrophone(granted = true)
        runCurrent()
        assertNull(voice.row.problem)
        engine.send(SpeechEvent.Result("empat"))
        assertEquals("satu dua tiga empat", voice.use())
    }

    @Test
    fun aRefusalBeforeAnyWordShowsTheBanner() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Failed(SpeechError.Permission))
        assertEquals(VoicePhase.Blocked, voice.phase)
        assertFalse(engine.open)
        voice.allow()
        assertEquals(VoicePhase.Idle, voice.phase)
    }

    @Test
    fun anUnknownFailureIsRetriedWithoutTheExtras() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Failed(SpeechError.Other))
        runCurrent()
        assertEquals(listOf(false, true), engine.asked.map { it.plain })
        engine.send(SpeechEvent.Failed(SpeechError.Other))
        assertEquals(VoiceProblem.Stopped, voice.row.problem)
    }

    @Test
    fun languagesMixOnlyWhenBothPacksAreInstalled() = runTest {
        val both = FakeEngine(SpeechSupport(installed = setOf("id-ID", "en-US")))
        started(both)
        assertEquals(listOf("en-US"), both.asked.single().mixWith)

        val one = FakeEngine(SpeechSupport(installed = setOf("en-US"), online = setOf("id-ID", "en-US")))
        started(one)
        assertEquals(emptyList<String>(), one.asked.single().mixWith)
    }

    @Test
    fun aFailedLanguageSwitchGoesOnInThePickedLanguageAlone() = runTest {
        val engine = FakeEngine(SpeechSupport(installed = setOf("id-ID", "en-US")))
        started(engine)
        engine.send(SpeechEvent.Failed(SpeechError.NotInstalled))
        runCurrent()
        assertEquals(listOf(false, true), engine.asked.map { it.plain })
        assertEquals("id-ID", engine.asked.last().language)
    }

    @Test
    fun leavingTheAppPausesWithTheWordsKept() = runTest {
        val engine = FakeEngine(support = null)
        val voice = started(engine)
        engine.send(SpeechEvent.Partial("satu dua"))
        voice.pause()
        assertEquals(VoiceProblem.Paused, voice.row.problem)
        assertFalse(engine.open)
        voice.retry()
        runCurrent()
        engine.send(SpeechEvent.Partial("tiga"))
        assertEquals("satu dua tiga", voice.row.words)
    }

    @Test
    fun aRecognizerThatNeverListsItsLanguagesDelaysOnlyTheFirstSession() = runTest {
        val engine = object : SpeechEngine {
            val asked = mutableListOf<SpeechRequest>()
            lateinit var send: (SpeechEvent) -> Unit
            override val canMix = false
            override val canDownload = false
            override fun start(request: SpeechRequest, onEvent: (SpeechEvent) -> Unit) {
                asked += request
                send = onEvent
            }
            override fun stop() = Unit
            override fun support(onResult: (SpeechSupport?) -> Unit) = Unit
            override fun download(language: String, onState: (DownloadState) -> Unit) = Unit
            override fun release() = Unit
        }
        val voice = DictationController(engine, AllowedMicrophone, InMemoryDictationSettings(), { indonesianPhone }, backgroundScope, { testScheduler.currentTime })
        voice.start()
        advanceTimeBy(601)
        assertEquals(1, engine.asked.size)
        engine.send(SpeechEvent.Result("satu"))
        runCurrent()
        assertEquals(2, engine.asked.size)
    }
}
