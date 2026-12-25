package dev.usetroupe.android.feature.chat.composer

import android.content.ComponentName
import android.content.IntentFilter
import android.os.Bundle
import android.os.Looper
import android.speech.RecognitionService
import android.speech.RecognitionSupport
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowSpeechRecognizer

/** What Android's recognizer is asked for, and what its callbacks become. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class SpeechEngineTest {
    private val context = RuntimeEnvironment.getApplication()
    private val events = mutableListOf<SpeechEvent>()

    private val mixed = SpeechRequest("id-ID", mixWith = listOf("en-US"), vocabulary = listOf("troupe-web", "Codex"))

    @Test
    fun theLanguageIsAlwaysSent() {
        for (sdk in listOf(26, 33, 34)) {
            val intent = mixed.toIntent("app", sdk)
            assertEquals("id-ID", intent.getStringExtra(RecognizerIntent.EXTRA_LANGUAGE))
            assertTrue(intent.getBooleanExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, false))
        }
    }

    @Test
    fun android14SwitchesBetweenTheUsersLanguagesOnly() {
        val intent = mixed.toIntent("app", sdk = 34)
        assertEquals("balanced", intent.getStringExtra(RecognizerIntent.EXTRA_ENABLE_LANGUAGE_SWITCH))
        assertEquals(listOf("id-ID", "en-US"), intent.getStringArrayListExtra(RecognizerIntent.EXTRA_LANGUAGE_SWITCH_ALLOWED_LANGUAGES))
        assertEquals(listOf("troupe-web", "Codex"), intent.getStringArrayListExtra(RecognizerIntent.EXTRA_BIASING_STRINGS))
        assertEquals("quality", intent.getStringExtra(RecognizerIntent.EXTRA_ENABLE_FORMATTING))
    }

    @Test
    fun olderPhonesAndThePlainRetryGetNoOptionalExtras() {
        val optional = listOf(
            RecognizerIntent.EXTRA_ENABLE_LANGUAGE_SWITCH,
            RecognizerIntent.EXTRA_ENABLE_FORMATTING,
            RecognizerIntent.EXTRA_BIASING_STRINGS,
            RecognizerIntent.EXTRA_SEGMENTED_SESSION,
        )
        for (intent in listOf(mixed.toIntent("app", sdk = 32), mixed.copy(plain = true).toIntent("app", sdk = 34))) {
            assertEquals(emptyList<String>(), optional.filter { intent.hasExtra(it) })
        }
        val android13 = mixed.toIntent("app", sdk = 33)
        assertEquals(optional.drop(1), optional.filter { android13.hasExtra(it) })
    }

    @Test
    fun everyErrorHasItsOwnMeaning() {
        assertEquals(
            listOf(
                SpeechError.Network, SpeechError.Network, SpeechError.Microphone, SpeechError.Other, SpeechError.Other, SpeechError.Silence, SpeechError.Silence,
                SpeechError.Busy, SpeechError.Permission, SpeechError.Busy, SpeechError.Disconnected, SpeechError.NotSupported, SpeechError.NotInstalled,
            ),
            (1..13).map(::speechError),
        )
    }

    private fun installRecognizer() {
        val service = ComponentName(context, "TestRecognitionService")
        shadowOf(context.packageManager).addServiceIfNotPresent(service)
        shadowOf(context.packageManager).addIntentFilterForService(service, IntentFilter(RecognitionService.SERVICE_INTERFACE))
    }

    private fun latest() = shadowOf(ShadowSpeechRecognizer.getLatestSpeechRecognizer())

    private fun results(vararg text: String) = Bundle().apply { putStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION, arrayListOf(*text)) }

    @Test
    fun callbacksBecomeEventsAndAFinishedSessionReusesTheRecognizer() {
        installRecognizer()
        val engine = AndroidSpeechEngine(context)
        engine.start(SpeechRequest("id-ID")) { events += it }
        shadowOf(Looper.getMainLooper()).idle()
        val first = latest()
        assertEquals("id-ID", first.lastRecognizerIntent.getStringExtra(RecognizerIntent.EXTRA_LANGUAGE))

        first.triggerOnPartialResults(results("buka", "bukan"))
        first.triggerOnSegmentResults(results("Buka file."))
        first.triggerOnResults(results("Buka file. Sekarang."))
        assertEquals(
            listOf(SpeechEvent.Partial("buka"), SpeechEvent.Segment("Buka file."), SpeechEvent.Result("Buka file. Sekarang.")),
            events,
        )

        engine.start(SpeechRequest("id-ID")) { events += it }
        assertFalse(first.isDestroyed)
        // A session cut short leaves its recognizer behind, so its late words reach nobody.
        engine.start(SpeechRequest("en-US")) { events += it }
        assertEquals("en-US", latest().lastRecognizerIntent.getStringExtra(RecognizerIntent.EXTRA_LANGUAGE))
        assertTrue(latest() !== first)
        engine.release()
    }

    @Test
    fun aRecognizerThatDoesNotReportDownloadsIsAskedWithoutAListener() {
        val states = mutableListOf<DownloadState>()
        var unheard = 0
        val listener = downloadListener(states::add) { unheard++ }
        listener.onError(SpeechRecognizer.ERROR_CANNOT_LISTEN_TO_DOWNLOAD_EVENTS)
        assertEquals(1, unheard)
        assertEquals(emptyList<DownloadState>(), states)
        listener.onProgress(40)
        listener.onError(SpeechRecognizer.ERROR_NETWORK)
        assertEquals(listOf(DownloadState.Running(40), DownloadState.Failed), states)
        assertEquals(1, unheard)
    }

    @Test
    fun supportIsReadFromTheRecognizerAndSilenceMeansUnknown() {
        installRecognizer()
        val answers = mutableListOf<SpeechSupport?>()
        val engine = AndroidSpeechEngine(context)
        engine.support { answers += it }
        latest().triggerSupportResult(
            RecognitionSupport.Builder()
                .setInstalledOnDeviceLanguages(listOf("en-US"))
                .setSupportedOnDeviceLanguages(listOf("id-ID"))
                .setOnlineLanguages(listOf("jv-ID"))
                .setPendingOnDeviceLanguages(listOf("su-ID"))
                .build(),
        )
        shadowOf(Looper.getMainLooper()).idle()
        engine.support { answers += it }
        latest().triggerSupportError(SpeechRecognizer.ERROR_CANNOT_CHECK_SUPPORT)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(
            SpeechSupport(installed = setOf("en-US"), online = setOf("jv-ID"), downloadable = setOf("id-ID", "su-ID")),
            answers.first(),
        )
        assertNull(answers.last())
        assertEquals(2, answers.size)
    }
}
