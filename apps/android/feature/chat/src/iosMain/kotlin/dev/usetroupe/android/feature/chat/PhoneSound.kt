package dev.usetroupe.android.feature.chat

import platform.AVFAudio.AVAudioSession
import platform.AVFAudio.AVAudioSessionCategoryPlayback
import platform.AVFAudio.AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation
import platform.AVFAudio.setActive
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue
import platform.darwin.dispatch_queue_create
import platform.posix.usleep

/** One for the whole app, so what one of its sounds does to the phone is over before the next one begins. */
internal val SoundQueue = dispatch_queue_create("dev.usetroupe.ios.sound", null)

/** iOS keeps the sound of a clip for a moment after it was paused, and does not let go of the phone's before. */
private const val FADE_MICROS = 300_000u

/** The phone's sound has one user in this app at a time: the microphone, or one clip. For the main thread. */
internal object PhoneSound {
    private var user: Any? = null
    private var stop: () -> Unit = {}

    /** [next] has it from now on, and [onLost] is called when another one takes it. */
    fun take(next: Any, onLost: () -> Unit) {
        if (user === next) return
        val before = stop
        user = next
        stop = onLost
        before()
    }

    /** What played in other apps goes on, unless somebody else here has the sound by now. */
    fun give(last: Any) {
        if (user !== last) return
        user = null
        stop = {}
        dispatch_async(SoundQueue) { if (!quiet()) usleep(FADE_MICROS).also { quiet() } }
    }

    private fun quiet() = AVAudioSession.sharedInstance().setActive(false, withOptions = AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation, error = null)

    /** Somebody tapped play, so it is heard with the silent switch on too, as in the phone's own apps. [then] is on the main thread. */
    fun forPlaying(then: () -> Unit) = dispatch_async(SoundQueue) {
        val sound = AVAudioSession.sharedInstance()
        sound.setCategory(AVAudioSessionCategoryPlayback, error = null)
        sound.setActive(true, error = null)
        dispatch_async(dispatch_get_main_queue(), then)
    }
}
