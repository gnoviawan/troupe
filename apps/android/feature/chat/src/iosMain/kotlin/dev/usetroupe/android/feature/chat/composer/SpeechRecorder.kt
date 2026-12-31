package dev.usetroupe.android.feature.chat.composer

import platform.AVFAudio.AVAudioEngine
import platform.AVFAudio.AVAudioEngineConfigurationChangeNotification
import platform.AVFAudio.AVAudioPCMBuffer
import platform.AVFAudio.AVAudioSession
import platform.AVFAudio.AVAudioSessionCategoryOptionDuckOthers
import platform.AVFAudio.AVAudioSessionCategoryRecord
import platform.AVFAudio.AVAudioSessionInterruptionNotification
import platform.AVFAudio.AVAudioSessionModeMeasurement
import platform.AVFAudio.AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation
import platform.AVFAudio.setActive
import platform.Foundation.NSNotificationCenter
import platform.darwin.NSObjectProtocol
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue
import platform.darwin.dispatch_queue_create

/** One for all recorders, so the microphone of one is off before that of the next goes on. */
private val AudioQueue = dispatch_queue_create("dev.usetroupe.ios.speech", null)

/** About twelve a second, at the 48,000 samples of an iPhone. */
private const val SAMPLES = 4096u

/**
 * The microphone, from [start] to [stop]. Both return at once: iOS takes a moment to change what the phone's sound
 * does. [onBuffer] and [onLost] come on the main thread, and not after [stop].
 */
internal class SpeechRecorder(private val onBuffer: (AVAudioPCMBuffer) -> Unit, private val onLost: (SpeechError) -> Unit) {
    private val engine = AVAudioEngine()
    private var stopped = false
    private var listeners: List<NSObjectProtocol> = emptyList()

    fun start() {
        listeners = listOf(
            // A call, or Siri.
            listen(AVAudioSessionInterruptionNotification, null) { onLost(SpeechError.Microphone) },
            // Other headphones: the engine stopped, and starts again with the next session.
            listen(AVAudioEngineConfigurationChangeNotification, engine) { if (!engine.running) onLost(SpeechError.Disconnected) },
        )
        dispatch_async(AudioQueue) { if (!record()) tell { onLost(SpeechError.Microphone) } }
    }

    private fun record(): Boolean {
        val sound = AVAudioSession.sharedInstance()
        if (!sound.setCategory(AVAudioSessionCategoryRecord, mode = AVAudioSessionModeMeasurement, options = AVAudioSessionCategoryOptionDuckOthers, error = null)) return false
        if (!sound.setActive(true, error = null)) return false
        val microphone = engine.inputNode
        val format = microphone.outputFormatForBus(0u)
        // Without a microphone it has no form, and a tap on that ends the app.
        if (format.sampleRate <= 0.0 || format.channelCount == 0u) return false
        microphone.installTapOnBus(0u, bufferSize = SAMPLES, format = format) { buffer, _ -> if (buffer != null) tell { onBuffer(buffer) } }
        engine.prepare()
        return engine.startAndReturnError(null)
    }

    fun stop() {
        stopped = true
        listeners.forEach { NSNotificationCenter.defaultCenter.removeObserver(it) }
        dispatch_async(AudioQueue) {
            engine.inputNode.removeTapOnBus(0u)
            engine.stop()
            AVAudioSession.sharedInstance().setActive(false, withOptions = AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation, error = null)
        }
    }

    private fun tell(news: () -> Unit) = dispatch_async(dispatch_get_main_queue()) { if (!stopped) news() }

    private fun listen(name: String?, of: Any?, then: () -> Unit): NSObjectProtocol =
        NSNotificationCenter.defaultCenter.addObserverForName(name, `object` = of, queue = null) { tell(then) }
}
