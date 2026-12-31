package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import platform.AVFoundation.AVAuthorizationStatusAuthorized
import platform.AVFoundation.AVAuthorizationStatusNotDetermined
import platform.AVFoundation.AVCaptureDevice
import platform.AVFoundation.AVMediaTypeAudio
import platform.AVFoundation.authorizationStatusForMediaType
import platform.AVFoundation.requestAccessForMediaType
import platform.Foundation.NSURL
import platform.Speech.SFSpeechRecognizer
import platform.Speech.SFSpeechRecognizerAuthorizationStatus
import platform.UIKit.UIApplication
import platform.UIKit.UIApplicationOpenSettingsURLString
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue

@Composable
internal actual fun rememberDictationPhone(): DictationPhone = remember { AppleDictationPhone() }

private class AppleDictationPhone : DictationPhone {
    override val microphone = AppleMicrophone()

    override fun engine(): SpeechEngine = AppleSpeechEngine()

    override fun languages(): PhoneLanguages = phoneLanguages()

    @Composable
    override fun OnMicrophone(onAnswer: (granted: Boolean) -> Unit) {
        microphone.onAnswer = onAnswer
    }
}

/** iOS asks two questions, for the microphone and for turning speech into text, and each of them once. */
private class AppleMicrophone : Microphone {
    var onAnswer: (Boolean) -> Unit = {}

    private val microphone get() = AVCaptureDevice.authorizationStatusForMediaType(AVMediaTypeAudio)
    private val speech get() = SFSpeechRecognizer.authorizationStatus()

    override val granted: Boolean
        get() = microphone == AVAuthorizationStatusAuthorized && speech == SFSpeechRecognizerAuthorizationStatus.SFSpeechRecognizerAuthorizationStatusAuthorized

    /** The second question comes only after a yes to the first. */
    override fun ask() = AVCaptureDevice.requestAccessForMediaType(AVMediaTypeAudio) { allowed ->
        if (!allowed) answer() else SFSpeechRecognizer.requestAuthorization { answer() }
    }

    override fun askAgain() {
        val asks = microphone == AVAuthorizationStatusNotDetermined ||
            microphone == AVAuthorizationStatusAuthorized && speech == SFSpeechRecognizerAuthorizationStatus.SFSpeechRecognizerAuthorizationStatusNotDetermined
        if (asks) return ask()
        val settings = NSURL.URLWithString(UIApplicationOpenSettingsURLString) ?: return
        UIApplication.sharedApplication.openURL(settings, options = emptyMap<Any?, Any>(), completionHandler = null)
    }

    private fun answer() = dispatch_async(dispatch_get_main_queue()) { onAnswer(granted) }
}

@Composable
internal actual fun KeepScreenOn(on: Boolean) {
    DisposableEffect(on) {
        UIApplication.sharedApplication.idleTimerDisabled = on
        onDispose { UIApplication.sharedApplication.idleTimerDisabled = false }
    }
}
